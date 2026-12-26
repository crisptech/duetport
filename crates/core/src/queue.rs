//! The mixed queue: songs from every service, played one after another.
//!
//! Rules (the user's, 2026-12-18):
//! - While songs wait, the queue takes over at the natural end of whatever plays: the pages hold
//!   the song just before its end (`hold`), say so (`ended`), and the next queued song starts in
//!   its own service. The window never switches service for it.
//! - A song started by hand plays now; the queue goes on when it ends.
//! - Ads are never paused, muted or cut by the queue: an ad plays out, then the queue goes on.
//! - Songs of a service that is switched off stay in the list and are passed over.
//! - When nothing waits, the playing service carries on with its own autoplay.
//! - A queued song that does not start is tried once more, then looked for in the other services
//!   (`elsewhere`, when that is on), then skipped; two in a row stop the queue until the user plays
//!   one of its songs. A song whose service is off or down is looked for at once.
//!
//! Saved to `queue.json` (the waiting songs only; the song playing is not restarted on launch).

use crate::elsewhere::Why;
use crate::protocol::Track;
use crate::state::Player;
use crate::store::{self, LoadNote};
use crate::svc::{PerSvc, Svc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;

/// Most songs kept waiting.
pub const MAX_ITEMS: usize = 200;
/// A queued song not playing after this long (ads not counted) is asked for once more.
pub const RETRY_MS: u64 = 6_000;
/// ...and skipped after this long.
pub const GIVE_UP_MS: u64 = 20_000;
/// A queued song that stops by itself this soon after it started gets play pressed again...
pub const SETTLE_MS: u64 = 5_000;
/// ...once it has been stopped this long (a start can report plays, stops, plays)...
pub const RESUME_AFTER_MS: u64 = 700;
/// ...at most this often.
pub const MAX_RESUMES: u8 = 2;
/// A track change this close to the old song's end is the site's own next song (the hold
/// missed it), not the user picking another one.
pub const END_SLACK_S: f64 = 3.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub id: u32,
    pub svc: Svc,
    /// The service's own link (`watch?v=..`, `/track/..`); checked by `protocol::track_link`.
    pub link: String,
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub art: Option<String>,
}

/// A song for the queue, before it has an id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewItem {
    pub svc: Svc,
    pub link: String,
    pub title: String,
    pub artist: String,
    pub art: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Its own service cannot play it: another one is looked for.
    Looking,
    /// Asked to start; not heard playing yet.
    Starting,
    Playing,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Now {
    pub item: Item,
    pub phase: Phase,
    /// When it was asked to start (moved on while an ad plays first), and whether it was asked twice.
    since_ms: u64,
    retried: bool,
    /// The track its service had before the start, to tell the new one from it.
    before: Option<(String, String)>,
    /// When it last began to play, when it was then seen stopped, and how often play was pressed
    /// again for it.
    playing_ms: u64,
    stopped_ms: Option<u64>,
    resumes: u8,
    /// The user paused: it stays paused.
    user_paused: bool,
    /// Started by the user from Home, not from the waiting list: watched the same way.
    asked: bool,
    /// The song's own service and link, when it plays from another one.
    moved: Option<(Svc, String)>,
    why: Why,
}

/// What the app does for the queue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Open this link in its service the site's own way (it starts playing).
    Open { svc: Svc, link: String },
    /// Look for this song (item id) in the other services.
    Look { id: u32, song: NewItem, why: Why },
    /// Press play in this service (its queued song stopped by itself just after it started).
    Play(Svc),
    /// Pause this service (the site went on to a song of its own past a missed hold).
    Pause(Svc),
    /// Something the panel shows changed.
    Changed,
}

#[derive(Serialize, Deserialize, Default)]
struct Saved {
    items: Vec<Item>,
    next_id: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Queue {
    items: Vec<Item>,
    next_id: u32,
    now: Option<Now>,
    /// Songs in a row that would not start.
    failed: u8,
    /// The queue stopped after songs would not start; it waits for the user.
    stopped: bool,
    /// What the panel says about the last thing that happened, if worth saying.
    note: Option<String>,
    /// The track that owned the bar at the last look.
    last: Option<Seen>,
    /// Services switched off (not saved here).
    off: PerSvc<bool>,
    /// Songs that cannot play may be looked for in the other services (the setting, and more than
    /// one service on).
    look: bool,
    /// The song before the one in progress: it can still begin after it was passed over.
    before: Option<Item>,
    /// The waiting songs a mix took the place of, to put back (not saved).
    replaced: Vec<Item>,
    /// The panel is open (not saved).
    pub open: bool,
    /// Changed since the last save.
    pub dirty: bool,
}

/// A track as last seen owning the bar: service, title, artist, position, duration.
type Seen = (Svc, String, String, Option<f64>, Option<f64>);

/// Puts a list in a random order (`seed` from the clock; fixed in tests).
pub fn shuffle<T>(items: &mut [T], seed: u64) {
    let mut x = seed | 1;
    for i in (1..items.len()).rev() {
        // xorshift64
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        items.swap(i, (x % (i as u64 + 1)) as usize);
    }
}

fn norm(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// The playing track is this queue song: same link when both are known, else the same title.
fn same_song(item: &Item, t: &Track) -> bool {
    match &t.link {
        Some(l) => *l == item.link || norm(&t.title) == norm(&item.title),
        None => norm(&t.title) == norm(&item.title),
    }
}

fn key(t: &Track) -> (String, String) {
    (norm(&t.title), norm(&t.artist))
}

impl Queue {
    pub fn load(path: &Path) -> (Queue, LoadNote) {
        let (saved, note) = store::load::<Saved>(path);
        let mut q = Queue::default();
        if let Some(s) = saved {
            q.items = s.items.into_iter().filter(|i| !i.title.is_empty() && !i.link.is_empty()).take(MAX_ITEMS).collect();
            q.next_id = s.next_id.max(q.items.iter().map(|i| i.id + 1).max().unwrap_or(0));
        }
        (q, note)
    }

    pub fn save(&mut self, path: &Path) -> std::io::Result<()> {
        store::save(path, &Saved { items: self.items.clone(), next_id: self.next_id }, false)?;
        self.dirty = false;
        Ok(())
    }

    pub fn items(&self) -> &[Item] {
        &self.items
    }

    pub fn now(&self) -> Option<&Now> {
        self.now.as_ref()
    }

    pub fn note(&self) -> Option<&str> {
        self.note.as_deref()
    }

    pub fn stopped(&self) -> bool {
        self.stopped
    }

    /// Songs wait and the queue is running: the pages should hold songs at their end.
    pub fn wants_hold(&self) -> bool {
        self.next_at().is_some() && !self.stopped
    }

    /// The next song to play: the first one whose service is on.
    fn next_at(&self) -> Option<usize> {
        self.items.iter().position(|i| self.look || !self.off[i.svc.idx()])
    }

    /// Switches a service on or off. Its song in progress is dropped with its page.
    pub fn set_on(&mut self, svc: Svc, on: bool) {
        self.off[svc.idx()] = !on;
        if !on {
            self.now = self.now.take().filter(|n| n.item.svc != svc || n.phase == Phase::Looking);
            self.last = self.last.take().filter(|l| l.0 != svc);
        }
    }

    pub fn set_look(&mut self, look: bool) {
        self.look = look;
    }

    /// The song being looked for in the other services.
    pub fn looking(&self) -> Option<u32> {
        self.now.as_ref().filter(|n| n.phase == Phase::Looking).map(|n| n.item.id)
    }

    /// The user paused this service: its queued song is not started again by itself.
    pub fn user_paused(&mut self, svc: Svc) {
        if let Some(n) = self.now.as_mut().filter(|n| n.item.svc == svc) {
            n.user_paused = true;
        }
    }

    /// Playback stopped for good (the sleep timer paused it): a start in progress is dropped,
    /// so nothing starts later by itself. The waiting songs stay.
    pub fn rest(&mut self) -> Vec<Action> {
        if self.now.take().is_some() { self.changed() } else { Vec::new() }
    }

    fn changed(&mut self) -> Vec<Action> {
        self.dirty = true;
        vec![Action::Changed]
    }

    /// Adds a song at the end. `None` when the queue is full.
    pub fn add(&mut self, n: NewItem) -> Option<u32> {
        if n.title.trim().is_empty() || n.link.is_empty() {
            return None;
        }
        if self.items.len() >= MAX_ITEMS {
            self.note = Some(format!("The queue is full ({MAX_ITEMS} songs). Remove some to add more."));
            self.dirty = true;
            return None;
        }
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        self.items.push(Item { id, svc: n.svc, link: n.link, title: n.title, artist: n.artist, art: n.art });
        self.note = None;
        self.dirty = true;
        Some(id)
    }

    /// Adds as many of these as fit; returns how many. Says so when some did not.
    pub fn add_many(&mut self, songs: Vec<NewItem>) -> usize {
        let want = songs.len();
        let n = songs.into_iter().map_while(|s| self.add(s)).count();
        if n > 0 && n < want {
            self.note = Some(format!("Added {n} of {want} songs: the queue is full ({MAX_ITEMS})."));
        }
        n
    }

    /// A mix was asked to play: its songs take the place of the waiting ones and the first starts.
    pub fn replace(&mut self, songs: Vec<NewItem>, name: &str, player: &Player, now_ms: u64) -> Vec<Action> {
        if songs.is_empty() || (!self.look && songs.iter().all(|s| self.off[s.svc.idx()])) {
            return Vec::new();
        }
        let old = std::mem::take(&mut self.items);
        self.failed = 0;
        self.stopped = false;
        self.add_many(songs);
        self.note = (!old.is_empty()).then(|| format!("\"{name}\" took the place of {} waiting song{}.", old.len(), if old.len() == 1 { "" } else { "s" }));
        self.replaced = old;
        self.start_next(player, now_ms)
    }

    /// Puts back the songs a mix took the place of. The song playing plays on.
    pub fn restore(&mut self) -> Vec<Action> {
        if self.replaced.is_empty() {
            return Vec::new();
        }
        self.items = std::mem::take(&mut self.replaced);
        self.note = None;
        self.changed()
    }

    /// What a mix saved from the queue holds: the queue's song playing now, then the waiting ones.
    pub fn songs(&self) -> Vec<NewItem> {
        let all = self.now.iter().filter(|n| !n.asked).map(|n| &n.item).chain(&self.items);
        all.map(|i| NewItem { svc: i.svc, link: i.link.clone(), title: i.title.clone(), artist: i.artist.clone(), art: i.art.clone() }).collect()
    }

    pub fn remove(&mut self, id: u32) -> Vec<Action> {
        let before = self.items.len();
        self.items.retain(|i| i.id != id);
        if self.items.len() == before { Vec::new() } else { self.changed() }
    }

    /// Moves a song to position `to` (clamped to the list).
    pub fn move_to(&mut self, id: u32, to: usize) -> Vec<Action> {
        let Some(from) = self.items.iter().position(|i| i.id == id) else { return Vec::new() };
        let to = to.min(self.items.len() - 1);
        if from == to {
            return Vec::new();
        }
        let it = self.items.remove(from);
        self.items.insert(to, it);
        self.changed()
    }

    /// Puts the waiting songs in a random order (`seed` from the clock; fixed in tests).
    pub fn shuffle(&mut self, seed: u64) -> Vec<Action> {
        if self.items.len() < 2 {
            return Vec::new();
        }
        shuffle(&mut self.items, seed);
        self.changed()
    }

    /// Empties the waiting list. The song playing plays on; the service then carries on.
    pub fn clear(&mut self) -> Vec<Action> {
        if self.items.is_empty() && self.note.is_none() && !self.stopped {
            return Vec::new();
        }
        self.items.clear();
        self.replaced.clear();
        self.stopped = false;
        self.failed = 0;
        self.note = None;
        self.changed()
    }

    fn start(&mut self, item: Item, player: &Player, now_ms: u64) -> Vec<Action> {
        let before = player.get(item.svc).meta.as_ref().map(key);
        if let Some(old) = self.now.take() {
            self.before = Some(old.item);
        }
        let link = item.link.clone();
        let svc = item.svc;
        let why = if self.off[svc.idx()] {
            Some(Why::Off)
        } else if player.get(svc).load_failed {
            Some(Why::PageDown)
        } else {
            None
        };
        self.now = Some(Now {
            item,
            phase: Phase::Starting,
            since_ms: now_ms,
            retried: false,
            before,
            playing_ms: now_ms,
            stopped_ms: None,
            resumes: 0,
            user_paused: false,
            asked: false,
            moved: None,
            why: Why::NoStart,
        });
        self.stopped = false;
        if let Some(why) = why.filter(|_| self.look) {
            return self.look_for(why, player, now_ms);
        }
        let mut fx = self.changed();
        fx.push(Action::Open { svc, link });
        fx
    }

    /// The song in progress cannot play where it is: the app looks for it elsewhere.
    fn look_for(&mut self, why: Why, player: &Player, now_ms: u64) -> Vec<Action> {
        // What plays now was there before: only a song that starts after this is the user's.
        if let Some((o, s)) = player.owner().map(|o| (o, player.get(o)))
            && let Some(t) = s.meta.as_ref().filter(|t| !t.title.is_empty() && !player.in_ad(o))
        {
            let k = key(t);
            self.last = Some((o, k.0, k.1, player.position_now(o, now_ms), s.duration));
        }
        let Some(n) = self.now.as_mut() else { return Vec::new() };
        n.phase = Phase::Looking;
        n.why = why;
        let i = &n.item;
        let look = Action::Look { id: i.id, song: NewItem { svc: i.svc, link: i.link.clone(), title: i.title.clone(), artist: i.artist.clone(), art: i.art.clone() }, why };
        let mut fx = self.changed();
        fx.push(look);
        fx
    }

    /// This service's page says it cannot play this song: no use waiting for it.
    pub fn refused(&mut self, svc: Svc, link: &str, player: &Player, now_ms: u64) -> Vec<Action> {
        let Some(n) = self.now.take_if(|n| n.phase == Phase::Starting && n.item.svc == svc && n.item.link == link) else { return Vec::new() };
        if self.look && n.moved.is_none() {
            self.now = Some(n);
            return self.look_for(Why::Paid, player, now_ms);
        }
        self.gave_up(&n.item.title, false, n.asked, player, now_ms)
    }

    /// The lookup's answer for song `id`: this one plays instead, or nothing does.
    pub fn found(&mut self, id: u32, other: Option<NewItem>, player: &Player, now_ms: u64) -> Vec<Action> {
        if self.looking() != Some(id) {
            return Vec::new();
        }
        let was = self.now.take().unwrap();
        let Some(o) = other else {
            // Only songs that were really tried count towards stopping: a list of songs whose
            // service is off is passed over to its end, as before.
            return self.gave_up(&was.item.title, was.why == Why::NoStart, was.asked, player, now_ms);
        };
        let from = (was.item.svc, was.item.link);
        let mut fx = self.start(Item { id, svc: o.svc, link: o.link, title: o.title, artist: o.artist, art: o.art }, player, now_ms);
        if let Some(n) = self.now.as_mut() {
            n.moved = Some(from);
            n.asked = was.asked;
        }
        if self.replaced.is_empty() {
            self.note = None;
        }
        fx.push(Action::Changed);
        fx
    }

    /// A song that did not start is passed over; two in a row stop the queue. One the user asked
    /// for on Home leaves everything as it was: the music from before may still be playing.
    fn gave_up(&mut self, title: &str, counts: bool, asked: bool, player: &Player, now_ms: u64) -> Vec<Action> {
        if asked {
            self.note = Some(format!("\"{title}\" did not start."));
            return self.changed();
        }
        self.failed += u8::from(counts);
        if self.failed >= 2 {
            self.stopped = true;
            self.note = Some(format!("\"{title}\" did not start either. The queue stopped; play one of its songs to go on."));
            return self.changed();
        }
        self.note = Some(format!("\"{title}\" did not start, so it was skipped."));
        let mut fx = self.start_next(player, now_ms);
        if fx.is_empty() {
            fx = self.changed();
        }
        fx
    }

    /// Plays this song now, from outside the waiting list (Home, or a match the user picked).
    pub fn play_song(&mut self, n: NewItem, player: &Player, now_ms: u64) -> Vec<Action> {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        self.failed = 0;
        let was_stopped = self.stopped;
        let fx = self.start(Item { id, svc: n.svc, link: n.link, title: n.title, artist: n.artist, art: n.art }, player, now_ms);
        self.stopped = was_stopped;
        if let Some(n) = self.now.as_mut() {
            n.asked = true;
        }
        fx
    }

    /// The song playing came from another service and the user does not want it: (its own link,
    /// the other's), and the next song starts or that service pauses.
    pub fn undo_move(&mut self, player: &Player, now_ms: u64) -> Option<((String, String), Vec<Action>)> {
        let n = self.now.take_if(|n| n.moved.is_some())?;
        let pair = (n.moved.unwrap().1, n.item.link);
        let mut fx = self.start_next(player, now_ms);
        if !fx.iter().any(|a| matches!(a, Action::Open { svc, .. } if *svc == n.item.svc)) {
            fx.push(Action::Pause(n.item.svc));
        }
        fx.push(Action::Changed);
        Some((pair, fx))
    }

    fn start_next(&mut self, player: &Player, now_ms: u64) -> Vec<Action> {
        let Some(i) = self.next_at().filter(|_| !self.stopped) else { return Vec::new() };
        let item = self.items.remove(i);
        self.start(item, player, now_ms)
    }

    /// The user picked a queued song: it plays now (out of its place in the list).
    pub fn play_now(&mut self, id: u32, player: &Player, now_ms: u64) -> Vec<Action> {
        let Some(i) = self.items.iter().position(|x| x.id == id && (self.look || !self.off[x.svc.idx()])) else { return Vec::new() };
        let item = self.items.remove(i);
        self.failed = 0;
        self.note = None;
        self.start(item, player, now_ms)
    }

    /// The user pressed Next. `true` when the queue took it (a song waits and no ad plays);
    /// otherwise Next goes to the site as before.
    pub fn next(&mut self, player: &Player, now_ms: u64) -> Option<Vec<Action>> {
        if !self.wants_hold() || player.owner().is_some_and(|o| player.in_ad(o)) {
            return None;
        }
        Some(self.start_next(player, now_ms))
    }

    /// A page says its song ended (held just before the end, or played out).
    pub fn ended(&mut self, svc: Svc, player: &Player, now_ms: u64) -> Vec<Action> {
        // A held song is over; the queue song, if it was this one, is done.
        if self.now.as_ref().is_some_and(|n| n.item.svc == svc && n.phase == Phase::Playing) {
            self.now = None;
        }
        if player.in_ad(svc) {
            return Vec::new();
        }
        let mut fx = Vec::new();
        if self.now.as_ref().is_none_or(|n| n.phase == Phase::Playing) {
            fx = self.start_next(player, now_ms);
        }
        if fx.is_empty() && self.now.is_none() && self.next_at().is_none() {
            // Last song done: nothing to show as playing from the queue.
            fx = vec![Action::Changed];
        }
        fx
    }

    /// Called on every tick and after page messages: follows starts, notices a missed hold and a
    /// song changed by hand.
    pub fn tick(&mut self, player: &Player, now_ms: u64) -> Vec<Action> {
        let mut fx = Vec::new();
        // A start in progress.
        if let Some(n) = &mut self.now
            && n.phase == Phase::Starting
        {
            let s = player.get(n.item.svc);
            let in_ad = player.in_ad(n.item.svc);
            if in_ad {
                // An ad comes first: the wait starts after it.
                n.since_ms = now_ms;
            } else if s.playing
                && let Some(t) = s.meta.as_ref().filter(|t| !t.title.is_empty())
                && (same_song(&n.item, t) || n.before.as_ref() != Some(&key(t)))
            {
                n.phase = Phase::Playing;
                n.playing_ms = now_ms;
                self.failed = 0;
                // The word on what a mix replaced stays: it offers to put the songs back.
                if self.replaced.is_empty() {
                    self.note = None;
                }
                fx.push(Action::Changed);
            } else {
                let waited = now_ms.saturating_sub(n.since_ms);
                if waited >= GIVE_UP_MS {
                    // Once per song: a match that does not start either is passed over.
                    if self.look && n.moved.is_none() {
                        fx.extend(self.look_for(Why::NoStart, player, now_ms));
                    } else {
                        let (title, asked) = (n.item.title.clone(), n.asked);
                        self.now = None;
                        fx.extend(self.gave_up(&title, true, asked, player, now_ms));
                    }
                } else if waited >= RETRY_MS && !n.retried && !s.playing {
                    n.retried = true;
                    fx.push(Action::Open { svc: n.item.svc, link: n.item.link.clone() });
                }
            }
        }
        // It started and stopped again by itself: press play once more.
        if let Some(n) = &mut self.now
            && n.phase == Phase::Playing
            && !n.user_paused
        {
            let svc = n.item.svc;
            if player.get(svc).playing {
                if n.stopped_ms.take().is_some() && n.resumes > 0 {
                    n.playing_ms = now_ms;
                }
            } else if player.owner() == Some(svc) && !player.in_ad(svc) {
                let at = *n.stopped_ms.get_or_insert(now_ms);
                if n.resumes < MAX_RESUMES && at.saturating_sub(n.playing_ms) <= SETTLE_MS && now_ms.saturating_sub(at) >= RESUME_AFTER_MS {
                    n.resumes += 1;
                    n.playing_ms = now_ms;
                    n.stopped_ms = None;
                    fx.push(Action::Play(svc));
                }
            }
        }
        // What owns the bar now, against the last look.
        let np = player.owner().map(|o| (o, player.get(o)));
        let cur = np.and_then(|(o, s)| s.meta.as_ref().filter(|t| !t.title.is_empty()).map(|t| (o, t, s)));
        if let Some((o, t, s)) = cur {
            let k = key(t);
            let changed = self.last.as_ref().is_some_and(|(ls, lt, la, _, _)| *ls == o && (lt, la) != (&k.0, &k.1));
            if changed && !player.in_ad(o) {
                let (_, _, _, pos, dur) = self.last.clone().unwrap();
                let ran_out = matches!((pos, dur), (Some(p), Some(d)) if d > 0.0 && p >= d - END_SLACK_S);
                let ours = self.now.as_ref().is_some_and(|n| n.item.svc == o && same_song(&n.item, t));
                if !ours {
                    // The queue song (if it was this service's) is over either way.
                    if self.now.as_ref().is_some_and(|n| n.item.svc == o && n.phase == Phase::Playing) {
                        self.now = None;
                        fx.push(Action::Changed);
                    }
                    // Another song started by hand while one was being looked for: that one it is.
                    let late = self.before.as_ref().is_some_and(|b| b.svc == o && same_song(b, t));
                    if !ran_out && s.playing && !late && self.looking().is_some() {
                        self.now = None;
                        fx.push(Action::Changed);
                    }
                    // The old song ran out and the site went on by itself: the hold missed it.
                    if ran_out && self.now.is_none() && self.wants_hold() {
                        fx.push(Action::Pause(o));
                        fx.extend(self.start_next(player, now_ms));
                    }
                }
            }
            if !player.in_ad(o) {
                // The position moved on to now: pages report it only every few seconds.
                self.last = Some((o, k.0, k.1, player.position_now(o, now_ms), s.duration));
            }
        }
        fx
    }

    /// The panel's view of the queue.
    pub fn to_json(&self) -> Value {
        let item = |i: &Item| json!({ "id": i.id, "svc": i.svc.key(), "title": i.title, "artist": i.artist, "art": i.art });
        json!({
            "open": self.open,
            "items": self.items.iter().map(item).collect::<Vec<_>>(),
            "now": self.now.as_ref().filter(|n| !n.asked).map(|n| {
                let mut v = item(&n.item);
                v["starting"] = json!(n.phase != Phase::Playing);
                v
            }),
            "note": self.note,
            "undo": !self.replaced.is_empty(),
            "stopped": self.stopped,
            "max": MAX_ITEMS,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::PageMsg;

    fn n(svc: Svc, id: &str, title: &str) -> NewItem {
        let link = match svc {
            Svc::Ytm => format!("watch?v={id}"),
            Svc::Spotify => format!("/track/{id}"),
            Svc::SoundCloud => format!("/artist/{id}"),
        };
        NewItem { svc, link, title: title.into(), artist: "A".into(), art: None }
    }

    fn track(title: &str, link: Option<&str>) -> Option<Track> {
        Some(Track { title: title.into(), artist: "A".into(), album: String::new(), artwork: None, link: link.map(String::from) })
    }

    /// A service plays `title` at position `t` of `d`.
    fn plays(p: &mut Player, svc: Svc, title: &str, link: Option<&str>, t: f64, d: f64, ms: u64) {
        p.page(svc, PageMsg::Meta(track(title, link)), ms);
        p.page(svc, PageMsg::Playback { playing: true, t: Some(t), d: Some(d) }, ms);
    }

    fn opens(fx: &[Action]) -> Vec<(Svc, String)> {
        fx.iter().filter_map(|a| if let Action::Open { svc, link } = a { Some((*svc, link.clone())) } else { None }).collect()
    }

    fn titles(q: &Queue) -> Vec<&str> {
        q.items().iter().map(|i| i.title.as_str()).collect()
    }

    fn three() -> Queue {
        let mut q = Queue::default();
        q.add(n(Svc::Spotify, "spot000001", "S1"));
        q.add(n(Svc::Ytm, "ytm0000001", "Y1"));
        q.add(n(Svc::Spotify, "spot000002", "S2"));
        q
    }

    #[test]
    fn adds_up_to_the_cap_and_edits_the_list() {
        let mut q = Queue::default();
        for i in 0..MAX_ITEMS {
            assert!(q.add(n(Svc::Ytm, &format!("vid{i:07}"), &format!("T{i}"))).is_some());
        }
        assert_eq!(q.add(n(Svc::Ytm, "vid9999999", "one too many")), None);
        assert!(q.note().unwrap().contains("full"), "says why");
        q.remove(q.items()[0].id);
        assert!(q.add(n(Svc::Ytm, "vid9999999", "fits again")).is_some());
        assert_eq!(q.note(), None);
        assert_eq!(q.add(NewItem { title: " ".into(), ..n(Svc::Ytm, "vid0000000", "x") }), None, "needs a title");

        let mut q = three();
        assert!(q.wants_hold());
        let id_s2 = q.items()[2].id;
        assert_eq!(q.move_to(id_s2, 0), vec![Action::Changed]);
        assert_eq!(titles(&q), ["S2", "S1", "Y1"]);
        assert!(q.move_to(id_s2, 0).is_empty(), "already there");
        q.move_to(id_s2, 99);
        assert_eq!(titles(&q), ["S1", "Y1", "S2"], "clamped to the end");
        q.remove(q.items()[1].id);
        assert_eq!(titles(&q), ["S1", "S2"]);
        assert!(q.remove(12345).is_empty());
        q.clear();
        assert!(q.items().is_empty() && !q.wants_hold());
    }

    #[test]
    fn a_mix_takes_the_place_of_the_waiting_songs_and_they_can_come_back() {
        let mut q = three();
        let p = Player::new(Svc::Ytm, true);
        let mix = || vec![n(Svc::SoundCloud, "c1", "C1"), n(Svc::Ytm, "ytm0000009", "Y9")];
        assert_eq!(opens(&q.replace(mix(), "Mix", &p, 0)), [(Svc::SoundCloud, "/artist/c1".into())]);
        assert_eq!((titles(&q), q.songs().len()), (vec!["Y9"], 2), "the song starting counts as the queue's");
        assert!(q.note().unwrap().contains("3 waiting songs") && q.to_json()["undo"] == true);
        q.restore();
        assert_eq!((titles(&q), q.note()), (vec!["S1", "Y1", "S2"], None));
        assert!(q.restore().is_empty(), "once");
        q.set_on(Svc::SoundCloud, false);
        q.set_on(Svc::Ytm, false);
        assert!(q.replace(mix(), "Mix", &p, 0).is_empty(), "nothing in it can play");
        assert_eq!(titles(&q).len(), 3, "so the queue is left alone");
        let mut q = Queue::default();
        q.add(n(Svc::Ytm, "vid0000000", "T"));
        assert_eq!(q.add_many((0..MAX_ITEMS).map(|i| n(Svc::Ytm, &format!("vid{i:07}"), "T")).collect()), MAX_ITEMS - 1);
        assert!(q.note().unwrap().starts_with("Added 199 of 200"));
    }

    #[test]
    fn shuffle_keeps_every_song_and_is_repeatable() {
        let mut a = Queue::default();
        for i in 0..20 {
            a.add(n(Svc::Ytm, &format!("vid{i:07}"), &format!("T{i}")));
        }
        let mut b = a.clone();
        a.shuffle(42);
        b.shuffle(42);
        assert_eq!(titles(&a), titles(&b));
        let mut sorted: Vec<_> = titles(&a).into_iter().map(String::from).collect();
        sorted.sort_by_key(|t| t[1..].parse::<u32>().unwrap());
        assert_eq!(sorted, (0..20).map(|i| format!("T{i}")).collect::<Vec<_>>());
        assert_ne!(titles(&a), (0..20).map(|i| format!("T{i}")).collect::<Vec<_>>(), "order changed");
    }

    #[test]
    fn hands_off_between_services_at_each_held_end() {
        let mut p = Player::new(Svc::Ytm, false);
        let mut q = three();
        plays(&mut p, Svc::Ytm, "Mine", Some("watch?v=mine000001"), 100.0, 200.0, 0);
        q.tick(&p, 0);
        // The YouTube Music song is held at its end: the first queued song (Spotify) starts.
        p.page(Svc::Ytm, PageMsg::Playback { playing: false, t: Some(199.9), d: Some(200.0) }, 1000);
        let fx = q.ended(Svc::Ytm, &p, 1000);
        assert_eq!(opens(&fx), [(Svc::Spotify, "/track/spot000001".into())]);
        assert_eq!(q.now().map(|n| n.phase), Some(Phase::Starting));
        assert_eq!(titles(&q), ["Y1", "S2"]);
        // Spotify plays it (no link from the page: matched by title).
        plays(&mut p, Svc::Spotify, "S1", None, 0.0, 180.0, 2500);
        q.tick(&p, 2500);
        assert_eq!(q.now().map(|n| n.phase), Some(Phase::Playing));
        // Its end: back to YouTube Music.
        let fx = q.ended(Svc::Spotify, &p, 200_000);
        assert_eq!(opens(&fx), [(Svc::Ytm, "watch?v=ytm0000001".into())]);
        plays(&mut p, Svc::Ytm, "Y1", Some("watch?v=ytm0000001"), 0.0, 200.0, 201_000);
        q.tick(&p, 201_000);
        // Same service next: Spotify again.
        let fx = q.ended(Svc::Ytm, &p, 400_000);
        assert_eq!(opens(&fx), [(Svc::Spotify, "/track/spot000002".into())]);
        assert!(!q.wants_hold(), "nothing waits now: the last song's service carries on");
        plays(&mut p, Svc::Spotify, "S2", None, 0.0, 180.0, 401_000);
        q.tick(&p, 401_000);
        assert!(q.ended(Svc::Spotify, &p, 600_000).iter().all(|a| *a == Action::Changed), "queue empty: nothing started");
        assert!(q.now().is_none());
    }

    #[test]
    fn a_song_played_by_hand_plays_then_the_queue_goes_on() {
        let mut p = Player::new(Svc::Ytm, false);
        let mut q = three();
        let fx = q.next(&p, 0).unwrap();
        assert_eq!(opens(&fx), [(Svc::Spotify, "/track/spot000001".into())]);
        plays(&mut p, Svc::Spotify, "S1", Some("/track/spot000001"), 10.0, 180.0, 1000);
        q.tick(&p, 1000);
        // The user picks another song in Spotify halfway through.
        plays(&mut p, Svc::Spotify, "Hand picked", Some("/track/hand000001"), 0.0, 150.0, 60_000);
        let fx = q.tick(&p, 60_000);
        assert!(opens(&fx).is_empty() && !fx.contains(&Action::Pause(Svc::Spotify)), "nothing is cut");
        assert!(q.now().is_none(), "the queue song is over");
        assert!(q.wants_hold(), "pages keep holding: the queue goes on after it");
        let fx = q.ended(Svc::Spotify, &p, 210_000);
        assert_eq!(opens(&fx), [(Svc::Ytm, "watch?v=ytm0000001".into())]);
    }

    #[test]
    fn a_missed_hold_is_caught_when_the_site_moves_on() {
        let mut p = Player::new(Svc::Ytm, false);
        let mut q = three();
        plays(&mut p, Svc::Ytm, "Mine", None, 198.5, 200.0, 0);
        q.tick(&p, 0);
        // The site rolled into its own next song without a held end.
        plays(&mut p, Svc::Ytm, "Autoplay", None, 0.3, 230.0, 1600);
        let fx = q.tick(&p, 1600);
        assert!(fx.contains(&Action::Pause(Svc::Ytm)));
        assert_eq!(opens(&fx), [(Svc::Spotify, "/track/spot000001".into())]);
    }

    #[test]
    fn ads_play_out_and_the_queue_waits_for_them() {
        let mut p = Player::new(Svc::Ytm, false);
        let mut q = three();
        plays(&mut p, Svc::Spotify, "Mine", None, 50.0, 200.0, 0);
        q.tick(&p, 0);
        // An ad: Next goes to the site, an ended report from it starts nothing.
        p.page(Svc::Spotify, PageMsg::Meta(track("Advertisement", None).map(|t| Track { artist: String::new(), ..t })), 1000);
        assert!(p.in_ad(Svc::Spotify));
        assert!(q.next(&p, 1000).is_none());
        assert!(opens(&q.ended(Svc::Spotify, &p, 1000)).is_empty());
        assert!(opens(&q.tick(&p, 1000)).is_empty(), "an ad is not a song change");
        // A queued song that meets an ad first: the wait for it starts after the ad.
        let mut p = Player::new(Svc::Ytm, false);
        let mut q = three();
        q.next(&p, 0);
        p.page(Svc::Spotify, PageMsg::Meta(track("Advertisement", None).map(|t| Track { artist: String::new(), ..t })), 500);
        p.page(Svc::Spotify, PageMsg::Playback { playing: true, t: Some(0.0), d: Some(30.0) }, 500);
        for ms in (1000..=40_000).step_by(1000) {
            assert!(opens(&q.tick(&p, ms)).is_empty(), "no retry or skip during the ad ({ms} ms)");
        }
        plays(&mut p, Svc::Spotify, "S1", None, 0.0, 180.0, 41_000);
        q.tick(&p, 41_000);
        assert_eq!(q.now().map(|n| n.phase), Some(Phase::Playing));
    }

    #[test]
    fn a_song_that_will_not_start_is_retried_once_then_skipped_and_two_stop_the_queue() {
        let p = Player::new(Svc::Ytm, false);
        let mut q = three();
        q.next(&p, 0);
        assert!(opens(&q.tick(&p, RETRY_MS - 1)).is_empty());
        assert_eq!(opens(&q.tick(&p, RETRY_MS)), [(Svc::Spotify, "/track/spot000001".into())], "asked once more");
        assert!(opens(&q.tick(&p, RETRY_MS + 1000)).is_empty(), "only once");
        let fx = q.tick(&p, GIVE_UP_MS);
        assert_eq!(opens(&fx), [(Svc::Ytm, "watch?v=ytm0000001".into())], "skipped to the next");
        assert!(q.note().unwrap().contains("S1"));
        let fx = q.tick(&p, 2 * GIVE_UP_MS + 1);
        assert!(opens(&fx).is_empty());
        assert!(q.stopped() && !q.wants_hold(), "two in a row: the queue stops");
        assert_eq!(titles(&q), ["S2"], "the rest is kept");
        assert!(q.next(&p, 2 * GIVE_UP_MS + 2).is_none(), "Next goes to the site while stopped");
        // Playing one of its songs starts it again.
        let id = q.items()[0].id;
        assert_eq!(opens(&q.play_now(id, &p, 50_000)), [(Svc::Spotify, "/track/spot000002".into())]);
        assert!(!q.stopped());
    }

    #[test]
    fn a_song_that_stops_by_itself_at_its_start_gets_play_pressed_again() {
        let started = || {
            let mut p = Player::new(Svc::Ytm, false);
            let mut q = three();
            q.next(&p, 0);
            plays(&mut p, Svc::Spotify, "S1", None, 0.0, 180.0, 1000);
            q.tick(&p, 1000);
            assert_eq!(q.now().map(|n| n.phase), Some(Phase::Playing));
            (p, q)
        };
        let stop = |p: &mut Player, ms| { p.page(Svc::Spotify, PageMsg::Playback { playing: false, t: Some(1.5), d: Some(180.0) }, ms); };
        let go = |p: &mut Player, ms| { p.page(Svc::Spotify, PageMsg::Playback { playing: true, t: Some(1.5), d: Some(180.0) }, ms); };
        let play = [Action::Play(Svc::Spotify)];
        let (mut p, mut q) = started();
        stop(&mut p, 2500);
        assert!(q.tick(&p, 2500).is_empty(), "a blip at the start is waited out");
        assert_eq!(q.tick(&p, 2500 + RESUME_AFTER_MS), play);
        go(&mut p, 3500);
        assert!(q.tick(&p, 3500).is_empty());
        stop(&mut p, 4000);
        q.tick(&p, 4000);
        assert_eq!(q.tick(&p, 5000), play, "a second time");
        stop(&mut p, 5200);
        q.tick(&p, 5200);
        assert!(q.tick(&p, 9000).is_empty(), "not a third");
        // Later stops, and the user's own pause, are left alone.
        let (mut p, mut q) = started();
        stop(&mut p, 1000 + SETTLE_MS + 500);
        q.tick(&p, 1000 + SETTLE_MS + 500);
        assert!(q.tick(&p, 20_000).is_empty());
        let (mut p, mut q) = started();
        q.user_paused(Svc::Spotify);
        stop(&mut p, 2500);
        q.tick(&p, 2500);
        assert!(q.tick(&p, 5000).is_empty());
        // The user started the other service: that one owns the bar now.
        let (mut p, mut q) = started();
        plays(&mut p, Svc::Ytm, "Mine", None, 0.0, 200.0, 2000);
        stop(&mut p, 2100);
        q.tick(&p, 2100);
        assert!(!q.tick(&p, 4000).contains(&Action::Play(Svc::Spotify)));
    }

    #[test]
    fn rest_drops_a_start_in_progress_and_keeps_the_waiting_songs() {
        let p = Player::new(Svc::Ytm, false);
        let mut q = three();
        assert!(q.rest().is_empty(), "nothing to drop");
        q.next(&p, 0);
        assert_eq!(q.rest(), [Action::Changed]);
        assert!(q.now().is_none());
        assert!(opens(&q.tick(&p, GIVE_UP_MS + RETRY_MS)).is_empty(), "no retry or skip starts a song later");
        assert_eq!(titles(&q), ["Y1", "S2"]);
    }

    #[test]
    fn play_now_takes_the_song_out_of_its_place() {
        let p = Player::new(Svc::Ytm, false);
        let mut q = three();
        let id = q.items()[1].id;
        assert_eq!(opens(&q.play_now(id, &p, 0)), [(Svc::Ytm, "watch?v=ytm0000001".into())]);
        assert_eq!(titles(&q), ["S1", "S2"]);
        assert!(q.play_now(999, &p, 0).is_empty());
    }

    #[test]
    fn saves_the_waiting_songs_and_moves_a_bad_file_aside() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("queue.json");
        let mut q = three();
        let p = Player::new(Svc::Ytm, false);
        q.next(&p, 0);
        q.save(&path).unwrap();
        assert!(!q.dirty);
        let (r, note) = Queue::load(&path);
        assert_eq!(note, LoadNote::Loaded);
        assert_eq!(titles(&r), ["Y1", "S2"], "the song that was playing is not restarted");
        assert!(r.now().is_none());
        let mut r = r;
        let id = r.add(n(Svc::Ytm, "ytm0000009", "New")).unwrap();
        assert!(r.items().iter().filter(|i| i.id == id).count() == 1 && id >= 3, "ids are not reused");
        std::fs::write(&path, "{ not json").unwrap();
        let (r, note) = Queue::load(&path);
        assert!(matches!(note, LoadNote::MovedAside(_)));
        assert!(r.items().is_empty());
        let (_, note) = Queue::load(&dir.path().join("none.json"));
        assert_eq!(note, LoadNote::Missing);
    }

    #[test]
    fn json_for_the_panel() {
        let p = Player::new(Svc::Ytm, false);
        let mut q = three();
        q.open = true;
        q.next(&p, 0);
        let v = q.to_json();
        assert_eq!(v["open"], true);
        assert_eq!(v["items"].as_array().unwrap().len(), 2);
        assert_eq!(v["now"]["title"], "S1");
        assert_eq!(v["now"]["svc"], "spotify");
        assert_eq!(v["now"]["starting"], true);
        assert!(v["items"][0].get("link").is_none(), "links stay on our side");
    }

    /// Asked for at 0; still silent at the end of the wait. Returns what the queue does then.
    fn silent(q: &mut Queue, p: &Player, at: u64) -> Vec<Action> {
        q.tick(p, at + RETRY_MS);
        q.tick(p, at + GIVE_UP_MS)
    }

    fn look_of(fx: &[Action]) -> Option<(u32, String, Why)> {
        fx.iter().find_map(|a| if let Action::Look { id, song, why } = a { Some((*id, song.title.clone(), *why)) } else { None })
    }

    #[test]
    fn a_song_that_does_not_start_is_looked_for_once() {
        let (mut q, p) = (three(), Player::new(Svc::Ytm, false));
        q.set_look(true);
        q.next(&p, 0).unwrap();
        let (id, title, why) = look_of(&silent(&mut q, &p, 0)).expect("looked for");
        assert_eq!((title.as_str(), why, q.looking()), ("S1", Why::NoStart, Some(id)));
        assert_eq!(q.to_json()["now"]["starting"], true);
        assert!(q.ended(Svc::Ytm, &p, 21_000).is_empty(), "nothing else starts meanwhile");
        let fx = q.found(id, Some(n(Svc::Ytm, "other00001", "S1 there")), &p, 22_000);
        assert_eq!(opens(&fx), [(Svc::Ytm, "watch?v=other00001".into())]);
        // That one is silent too: passed over, not looked for again.
        let fx = silent(&mut q, &p, 22_000);
        assert_eq!((look_of(&fx), opens(&fx).len()), (None, 1), "{fx:?}");
        assert!(q.note().unwrap().contains("skipped"));
    }

    #[test]
    fn a_service_that_is_off_or_down_is_not_waited_for() {
        let (mut q, mut p) = (three(), Player::new(Svc::Ytm, false));
        q.set_on(Svc::Spotify, false);
        q.set_look(true);
        let (id, title, why) = look_of(&q.next(&p, 0).unwrap()).unwrap();
        assert_eq!((title.as_str(), why), ("S1", Why::Off));
        // Not found: on to the next, and songs of a service that is off never stop the queue.
        assert_eq!(opens(&q.found(id, None, &p, 10)), [(Svc::Ytm, "watch?v=ytm0000001".into())]);
        assert!(!q.stopped());
        p.load_result(Svc::Ytm, false);
        q.set_on(Svc::Spotify, true);
        let id = q.add(n(Svc::Ytm, "ytm0000009", "Y9")).unwrap();
        assert_eq!(look_of(&q.play_now(id, &p, 50)).unwrap().2, Why::PageDown);
        // Without the setting the song is passed over, as before.
        let (mut q, p) = (three(), Player::new(Svc::Ytm, false));
        q.set_on(Svc::Spotify, false);
        assert_eq!(opens(&q.next(&p, 0).unwrap()), [(Svc::Ytm, "watch?v=ytm0000001".into())]);
    }

    #[test]
    fn a_song_for_paid_accounts_is_not_waited_for() {
        let (mut q, p) = (three(), Player::new(Svc::Ytm, false));
        q.set_look(true);
        q.next(&p, 0).unwrap();
        assert!(q.refused(Svc::Spotify, "/track/other", &p, 900).is_empty(), "another song");
        assert_eq!(look_of(&q.refused(Svc::Spotify, "/track/spot000001", &p, 900)).unwrap().2, Why::Paid);
        let (mut q, p) = (three(), Player::new(Svc::Ytm, false));
        q.next(&p, 0).unwrap();
        assert_eq!(opens(&q.refused(Svc::Spotify, "/track/spot000001", &p, 900)), [(Svc::Ytm, "watch?v=ytm0000001".into())], "passed over at once");
    }

    #[test]
    fn undo_goes_on_with_the_next_song() {
        let (mut q, mut p) = (three(), Player::new(Svc::Ytm, false));
        q.set_look(true);
        q.next(&p, 0).unwrap();
        let id = look_of(&silent(&mut q, &p, 0)).unwrap().0;
        q.found(id, Some(n(Svc::SoundCloud, "other", "S1")), &p, 21_000);
        plays(&mut p, Svc::SoundCloud, "S1", Some("/artist/other"), 1.0, 100.0, 21_500);
        q.tick(&p, 21_500);
        let ((own, other), fx) = q.undo_move(&p, 22_000).unwrap();
        assert_eq!((own.as_str(), other.as_str()), ("/track/spot000001", "/artist/other"));
        assert_eq!(opens(&fx), [(Svc::Ytm, "watch?v=ytm0000001".into())]);
        assert!(fx.contains(&Action::Pause(Svc::SoundCloud)));
        assert!(q.undo_move(&p, 22_000).is_none());
    }

    #[test]
    fn a_song_from_home_is_watched_without_touching_the_list() {
        let (mut q, p) = (three(), Player::new(Svc::Ytm, false));
        q.set_look(true);
        let fx = q.play_song(n(Svc::Spotify, "home000001", "H"), &p, 0);
        assert_eq!(opens(&fx), [(Svc::Spotify, "/track/home000001".into())]);
        assert!(q.to_json()["now"].is_null() && q.songs().len() == 3, "not part of the queue");
        let id = look_of(&silent(&mut q, &p, 0)).unwrap().0;
        assert!(opens(&q.found(id, None, &p, 25_000)).is_empty(), "what played before plays on");
        assert_eq!((q.items().len(), q.stopped(), q.now().is_none()), (3, false, true));
    }

    #[test]
    fn a_song_the_queue_had_just_started_does_not_end_the_lookup() {
        let (mut q, mut p) = (three(), Player::new(Svc::Ytm, false));
        q.set_look(true);
        plays(&mut p, Svc::Ytm, "Old", None, 5.0, 100.0, 0);
        q.tick(&p, 0);
        q.set_on(Svc::Spotify, false);
        let (spotify, ytm) = (q.items()[0].id, q.items()[1].id);
        q.play_now(ytm, &p, 100);
        // Passed over while it was still starting; it begins only now.
        assert!(look_of(&q.play_now(spotify, &p, 200)).is_some());
        plays(&mut p, Svc::Ytm, "Y1", Some("watch?v=ytm0000001"), 0.0, 100.0, 300);
        q.tick(&p, 400);
        assert_eq!(q.looking(), Some(spotify));
    }

    #[test]
    fn a_song_started_by_hand_ends_the_lookup() {
        let (mut q, mut p) = (three(), Player::new(Svc::Ytm, false));
        q.set_look(true);
        plays(&mut p, Svc::Ytm, "Old", None, 5.0, 100.0, 0);
        q.tick(&p, 0);
        let id = q.items()[0].id;
        q.play_now(id, &p, 0);
        silent(&mut q, &p, 0);
        assert!(q.looking().is_some());
        plays(&mut p, Svc::Ytm, "By hand", None, 0.5, 100.0, 21_000);
        q.tick(&p, 21_000);
        assert_eq!(q.looking(), None);
    }
}
