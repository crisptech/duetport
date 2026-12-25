//! The self-test's stand-in for the Discord app: the same kind of pipe under a test name. It
//! records what it is told to show, can turn a status down, and can "restart".

use crate::discord::{OP_FRAME, OP_HANDSHAKE, Pipe};
use serde_json::{Value, json};
use std::{
    fs::File,
    os::windows::io::FromRawHandle,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{ERROR_PIPE_CONNECTED, INVALID_HANDLE_VALUE},
        Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX},
        System::Pipes::{ConnectNamedPipe, CreateNamedPipeW, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE},
    },
    core::HSTRING,
};

#[derive(Default)]
pub struct Seen {
    pub client: String,
    pub connections: u32,
    pub connected: bool,
    /// Every status received, in order (null: cleared), and when.
    pub shown: Vec<(Value, Instant)>,
    /// Close the connection and take a new one.
    pub restart: bool,
    /// Answer statuses with this error code.
    pub refuse: Option<i64>,
}

pub type Fake = Arc<Mutex<Seen>>;

/// Starts listening on `<prefix>0`, for as long as the process runs.
pub fn start(prefix: &str) -> Fake {
    let fake = Fake::default();
    let (seen, name) = (fake.clone(), HSTRING::from(format!(r"\\.\pipe\{prefix}0")));
    std::thread::spawn(move || {
        loop {
            let h = unsafe { CreateNamedPipeW(&name, PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_TYPE_BYTE | PIPE_REJECT_REMOTE_CLIENTS, 1, 65536, 65536, 0, None) };
            if h == INVALID_HANDLE_VALUE {
                return;
            }
            // The handle belongs to the pipe from here on and closes with it.
            let mut pipe = Pipe::new(unsafe { File::from_raw_handle(h.0) });
            if let Err(e) = unsafe { ConnectNamedPipe(h, None) }
                && e.code() != ERROR_PIPE_CONNECTED.to_hresult()
            {
                continue;
            }
            seen.lock().unwrap().connections += 1;
            serve(&mut pipe, &seen);
            seen.lock().unwrap().connected = false;
        }
    });
    fake
}

fn serve(pipe: &mut Pipe, seen: &Fake) {
    loop {
        if std::mem::take(&mut seen.lock().unwrap().restart) {
            return;
        }
        let answer = match pipe.recv(Instant::now() + Duration::from_millis(50)) {
            Err(_) => return,
            Ok(None) => continue,
            Ok(Some((OP_HANDSHAKE, v))) => {
                let mut s = seen.lock().unwrap();
                (s.client, s.connected) = (v["client_id"].as_str().unwrap_or("").into(), true);
                json!({ "cmd": "DISPATCH", "evt": "READY", "data": { "v": 1 } })
            }
            Ok(Some((_, v))) => {
                let mut s = seen.lock().unwrap();
                s.shown.push((v["args"]["activity"].clone(), Instant::now()));
                match s.refuse {
                    Some(code) => json!({ "cmd": v["cmd"], "evt": "ERROR", "data": { "code": code, "message": "no" }, "nonce": v["nonce"] }),
                    None => json!({ "cmd": v["cmd"], "evt": null, "data": v["args"]["activity"], "nonce": v["nonce"] }),
                }
            }
        };
        if pipe.send(OP_FRAME, &answer).is_err() {
            return;
        }
    }
}
