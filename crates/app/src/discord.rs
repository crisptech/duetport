//! The link to the Discord app on this PC: its local named pipe, on a thread of its own that runs
//! only while the setting is on. Nothing here goes over the network and no sign-in is involved.
//! Frames are `[op: u32 le][length: u32 le][json]`. Discord drops the status by itself when the
//! pipe closes, so quitting Duetport needs no goodbye.

use crate::{UserEvent, log::log};
use duetport_core::presence::APP_ID;
use serde_json::{Value, json};
use std::{
    fs::{File, OpenOptions},
    io::{self, Read, Write},
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    time::{Duration, Instant},
};
use tao::event_loop::EventLoopProxy;
use windows::Win32::{Foundation::HANDLE, System::Pipes::PeekNamedPipe};

pub const OP_HANDSHAKE: u32 = 0;
pub const OP_FRAME: u32 = 1;
pub const OP_CLOSE: u32 = 2;
const OP_PING: u32 = 3;
const OP_PONG: u32 = 4;

/// How long Discord gets to answer.
const ANSWER: Duration = Duration::from_secs(5);
/// Its answers are a few KB; anything much larger is not Discord.
const FRAME_MAX: usize = 1024 * 1024;
/// The pipe's other end may know who we are, not act as us (SECURITY_IDENTIFICATION).
const IDENTIFY_ONLY: u32 = 0x0001_0000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    Off,
    /// Discord was not found (not installed or not running); looked for again and again.
    Waiting,
    Connected,
    /// Discord answered with this error code.
    Refused(i64),
}

impl Link {
    pub fn to_json(self) -> Value {
        match self {
            Link::Off => Value::Null,
            Link::Waiting => json!("waiting"),
            Link::Connected => json!("connected"),
            Link::Refused(code) => json!(format!("error {code}")),
        }
    }
}

/// One end of a Discord pipe. Reads never wait past a deadline.
pub struct Pipe(File);

impl Pipe {
    pub fn new(f: File) -> Self {
        Pipe(f)
    }

    fn waiting(&self) -> io::Result<usize> {
        let mut n = 0;
        unsafe { PeekNamedPipe(HANDLE(self.0.as_raw_handle()), None, 0, None, Some(&mut n), None) }.map_err(io::Error::other)?;
        Ok(n as usize)
    }

    fn read_exact_by(&mut self, buf: &mut [u8], by: Instant) -> io::Result<()> {
        let mut at = 0;
        while at < buf.len() {
            let n = self.waiting()?.min(buf.len() - at);
            if n > 0 {
                self.0.read_exact(&mut buf[at..at + n])?;
                at += n;
            } else if Instant::now() >= by {
                return Err(io::ErrorKind::TimedOut.into());
            } else {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        Ok(())
    }

    /// The next frame, or `None` when none has begun to arrive by `by`.
    pub fn recv(&mut self, by: Instant) -> io::Result<Option<(u32, Value)>> {
        while self.waiting()? == 0 {
            if Instant::now() >= by {
                return Ok(None);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let rest = Instant::now() + ANSWER;
        let mut head = [0u8; 8];
        self.read_exact_by(&mut head, rest)?;
        let op = u32::from_le_bytes(head[..4].try_into().unwrap());
        let len = u32::from_le_bytes(head[4..].try_into().unwrap()) as usize;
        if len > FRAME_MAX {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut body = vec![0; len];
        self.read_exact_by(&mut body, rest)?;
        Ok(Some((op, serde_json::from_slice(&body).unwrap_or(Value::Null))))
    }

    pub fn send(&mut self, op: u32, v: &Value) -> io::Result<()> {
        let body = v.to_string();
        let mut b = Vec::with_capacity(8 + body.len());
        b.extend(op.to_le_bytes());
        b.extend((body.len() as u32).to_le_bytes());
        b.extend(body.as_bytes());
        self.0.write_all(&b)
    }

    /// The next answer to us: pings are answered on the way.
    fn answer(&mut self, by: Instant) -> Result<Option<Value>, Failed> {
        while let Some((op, v)) = self.recv(by)? {
            match op {
                OP_PING => self.send(OP_PONG, &v)?,
                OP_CLOSE => return Err(Failed::Refused(v["code"].as_i64().unwrap_or(0))),
                OP_FRAME => return Ok(Some(v)),
                _ => {}
            }
        }
        Ok(None)
    }
}

enum Failed {
    Gone,
    Refused(i64),
}

impl From<io::Error> for Failed {
    fn from(_: io::Error) -> Self {
        Failed::Gone
    }
}

struct Conn {
    pipe: Pipe,
    nonce: u64,
}

impl Conn {
    /// Discord listens on the first free of ten pipes (another one runs when, say, its beta does).
    fn open(prefix: &str) -> Result<Conn, Failed> {
        let mut failed = Failed::Gone;
        for i in 0..10 {
            let Ok(f) = OpenOptions::new().read(true).write(true).security_qos_flags(IDENTIFY_ONLY).open(format!(r"\\.\pipe\{prefix}{i}")) else { continue };
            let mut pipe = Pipe::new(f);
            match pipe.send(OP_HANDSHAKE, &json!({ "v": 1, "client_id": APP_ID })).map_err(Failed::from).and_then(|_| pipe.answer(Instant::now() + ANSWER)) {
                Ok(Some(v)) if v["evt"] == "READY" => return Ok(Conn { pipe, nonce: 0 }),
                Ok(Some(v)) if v["evt"] == "ERROR" => failed = Failed::Refused(v["data"]["code"].as_i64().unwrap_or(0)),
                Err(e @ Failed::Refused(_)) => failed = e,
                _ => {}
            }
        }
        Err(failed)
    }

    /// Shows this activity (null: none). `Ok(Some(code))`: Discord said no but stays connected.
    fn show(&mut self, activity: &Value) -> Result<Option<i64>, Failed> {
        self.nonce += 1;
        let nonce = self.nonce.to_string();
        self.pipe.send(OP_FRAME, &json!({ "cmd": "SET_ACTIVITY", "args": { "pid": std::process::id(), "activity": activity }, "nonce": nonce }))?;
        let by = Instant::now() + ANSWER;
        while let Some(v) = self.pipe.answer(by)? {
            if v["nonce"] == nonce.as_str() {
                return Ok((v["evt"] == "ERROR").then(|| v["data"]["code"].as_i64().unwrap_or(0)));
            }
        }
        Err(Failed::Gone)
    }

    /// Answers pings and notices that Discord closed.
    fn check(&mut self) -> Result<(), Failed> {
        while self.pipe.answer(Instant::now())?.is_some() {}
        Ok(())
    }
}

pub struct Discord {
    /// The thread ends when this is dropped, clearing the status on its way out.
    tx: Option<Sender<Value>>,
    pub link: Link,
    /// Counts the threads started, so a late report of an earlier one is not taken for the new one's.
    turn: u32,
    proxy: EventLoopProxy<UserEvent>,
    /// The pipes' name without the number at its end. Test pages never use the real one.
    prefix: String,
    /// How often a missing Discord is looked for, and a connected one checked.
    poll: Duration,
}

impl Discord {
    pub fn new(proxy: EventLoopProxy<UserEvent>, fixture: bool) -> Self {
        let (prefix, poll) = if fixture { (format!("duetport-fixture-{}-", std::process::id()), 1) } else { ("discord-ipc-".into(), 15) };
        Discord { tx: None, link: Link::Off, turn: 0, proxy, prefix, poll: Duration::from_secs(poll) }
    }

    pub fn is_on(&self) -> bool {
        self.tx.is_some()
    }

    pub fn prefix(&self) -> &str {
        &self.prefix
    }

    pub fn set_on(&mut self, on: bool) {
        if on == self.is_on() {
            return;
        }
        self.turn += 1;
        if !on {
            (self.tx, self.link) = (None, Link::Off);
            return;
        }
        let (tx, rx) = channel();
        (self.tx, self.link) = (Some(tx), Link::Waiting);
        let (proxy, prefix, poll, turn) = (self.proxy.clone(), self.prefix.clone(), self.poll, self.turn);
        std::thread::spawn(move || {
            run(&rx, &prefix, poll, |link| {
                let _ = proxy.send_event(UserEvent::Discord(turn, link));
            })
        });
    }

    /// Null clears the status.
    pub fn show(&self, activity: Value) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(activity);
        }
    }

    /// A report from the thread. Returns whether it changed anything.
    pub fn report(&mut self, turn: u32, link: Link) -> bool {
        let new = turn == self.turn && self.is_on() && self.link != link;
        if new {
            self.link = link;
        }
        new
    }
}

fn run(rx: &Receiver<Value>, prefix: &str, poll: Duration, tell: impl Fn(Link)) {
    let mut want = Value::Null;
    let mut shown = Value::Null;
    let mut conn: Option<Conn> = None;
    let mut next_try = Instant::now();
    let mut last = Link::Waiting;
    let mut tell = |link: Link| {
        if link != last {
            last = link;
            log(format!("discord: {link:?}"));
            tell(link);
        }
    };
    loop {
        let mut fresh = false;
        if conn.is_none() && Instant::now() >= next_try {
            next_try = Instant::now() + poll;
            match Conn::open(prefix) {
                Ok(c) => {
                    (conn, shown, fresh) = (Some(c), Value::Null, true);
                    tell(Link::Connected);
                }
                Err(Failed::Gone) => tell(Link::Waiting),
                Err(Failed::Refused(code)) => {
                    tell(Link::Refused(code));
                    next_try += poll * 3;
                }
            }
        }
        if let Some(c) = &mut conn {
            let r = if want != shown { c.show(&want) } else { c.check().map(|_| None) };
            match r {
                Ok(code) => {
                    if want != shown {
                        shown = want.clone();
                        tell(code.map_or(Link::Connected, Link::Refused));
                    }
                }
                Err(e) => {
                    // Discord closed or restarted: look for it at once, then at the usual pace.
                    conn = None;
                    tell(if let Failed::Refused(code) = e { Link::Refused(code) } else { Link::Waiting });
                    if !fresh {
                        next_try = Instant::now();
                        continue;
                    }
                }
            }
        }
        let wait = if conn.is_some() { poll } else { next_try.saturating_duration_since(Instant::now()) };
        match rx.recv_timeout(wait) {
            Ok(v) => want = rx.try_iter().last().unwrap_or(v),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                if let Some(c) = &mut conn
                    && !shown.is_null()
                {
                    let _ = c.show(&Value::Null);
                }
                return;
            }
        }
    }
}
