//! Mixes: the user's own playlists, with songs from every service, kept on this PC.
//!
//! A mix is a name and an ordered list of songs in the queue's shape (service, link, title,
//! artist, artwork). Playing one hands its songs to the queue. Saved to `mixes.json`; a single mix
//! can be written to a file of its own and read back. Everything read from a file is checked as a
//! page's messages are: only a service's own song links, only web images, text cut to size.

use crate::protocol::{clean_text, image_url, song_link};
use crate::queue::{Item, MAX_ITEMS, NewItem};
use crate::store::{self, LoadNote};
use crate::svc::{PerSvc, Svc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::path::Path;

pub const MAX_MIXES: usize = 100;
/// As many as the queue holds, so a whole mix always fits.
pub const MAX_SONGS: usize = MAX_ITEMS;
pub const MAX_NAME: usize = 80;
/// An exported mix of 200 songs is about 60 KB.
pub const MAX_FILE: usize = 1024 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub struct Mix {
    pub id: u32,
    pub name: String,
    /// Ids are unique across all mixes.
    pub items: Vec<Item>,
}

/// What came of adding a song.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Added {
    Yes,
    Already,
    Full,
    NoMix,
}

/// A service page being read into a new mix.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reading {
    pub svc: Svc,
    /// Tells this read from an earlier, stopped one.
    pub id: u32,
    pub title: String,
    pub count: u32,
    pub total: Option<u32>,
}

/// What a page answered: its songs, and how many it says it has.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PageSongs {
    pub title: String,
    pub total: Option<u32>,
    pub songs: Vec<NewItem>,
    /// The read ran out of time.
    pub cut: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Mixes {
    mixes: Vec<Mix>,
    next_id: u32,
    /// The mix shown as a list (not saved).
    open: Option<u32>,
    /// While set, every + adds to this mix instead of the queue (not saved); songs added so far.
    adding: Option<(u32, u32)>,
    /// The "Add to a mix" list is open (not saved).
    pub pick: bool,
    /// The album or playlist page behind that list: service, name, songs it says it has.
    pub page: Option<(Svc, String, Option<u32>)>,
    pub reading: Option<Reading>,
    /// What to say about the last thing that happened.
    pub note: Option<String>,
    pub dirty: bool,
}

#[derive(Serialize, Deserialize)]
struct SavedSong {
    svc: String,
    link: String,
    title: String,
    #[serde(default)]
    artist: String,
    #[serde(default)]
    art: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct SavedMix {
    /// 1: the format of an exported file.
    #[serde(default, rename = "duetportMix", skip_serializing_if = "is_zero")]
    format: u32,
    name: String,
    songs: Vec<SavedSong>,
}

#[derive(Serialize, Deserialize)]
struct Saved {
    mixes: Vec<SavedMix>,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// A name as typed, tidied: one line, single spaces, not too long. `None` when nothing is left.
pub fn clean_name(s: &str) -> Option<String> {
    let s: String = s.split_whitespace().collect::<Vec<_>>().join(" ").chars().filter(|c| !c.is_control()).take(MAX_NAME).collect();
    let s = s.trim().to_string();
    (!s.is_empty()).then_some(s)
}

/// A song from a file, held to the rules a page's messages are held to.
fn checked(s: SavedSong) -> Option<NewItem> {
    let svc = Svc::from_key(&s.svc)?;
    let title = clean_text(&s.title);
    (!title.is_empty()).then_some(())?;
    Some(NewItem { svc, link: song_link(svc, &s.link)?, title, artist: clean_text(&s.artist), art: s.art.as_deref().and_then(image_url) })
}

fn saved(m: &Mix, format: u32) -> SavedMix {
    let songs = m.items.iter().map(|i| SavedSong { svc: i.svc.key().into(), link: i.link.clone(), title: i.title.clone(), artist: i.artist.clone(), art: i.art.clone() });
    SavedMix { format, name: m.name.clone(), songs: songs.collect() }
}

impl Mixes {
    pub fn load(path: &Path) -> (Mixes, LoadNote) {
        let (file, note) = store::load::<Saved>(path);
        let mut m = Mixes::default();
        for s in file.map(|s| s.mixes).unwrap_or_default().into_iter().take(MAX_MIXES) {
            let songs: Vec<_> = s.songs.into_iter().filter_map(checked).collect();
            m.create(&s.name, songs);
        }
        m.dirty = false;
        m.note = None;
        (m, note)
    }

    pub fn save(&mut self, path: &Path) -> std::io::Result<()> {
        store::save(path, &Saved { mixes: self.mixes.iter().map(|m| saved(m, 0)).collect() }, false)?;
        self.dirty = false;
        Ok(())
    }

    pub fn list(&self) -> &[Mix] {
        &self.mixes
    }

    pub fn get(&self, id: u32) -> Option<&Mix> {
        self.mixes.iter().find(|m| m.id == id)
    }

    fn get_mut(&mut self, id: u32) -> Option<&mut Mix> {
        self.mixes.iter_mut().find(|m| m.id == id)
    }

    fn new_id(&mut self) -> u32 {
        self.next_id += 1;
        self.next_id
    }

    /// `name`, or `name 2`, `name 3`... when another mix has it.
    fn free_name(&self, name: &str, but: Option<u32>) -> String {
        let base = clean_name(name).unwrap_or_else(|| "My mix".into());
        let taken = |n: &str| self.mixes.iter().any(|m| Some(m.id) != but && m.name.to_lowercase() == n.to_lowercase());
        let mut n = base.clone();
        let mut k = 2;
        while taken(&n) {
            n = format!("{base} {k}");
            k += 1;
        }
        n
    }

    /// Makes a mix, the same song once. `None` when there are too many mixes already.
    pub fn create(&mut self, name: &str, songs: Vec<NewItem>) -> Option<u32> {
        if self.mixes.len() >= MAX_MIXES {
            self.note = Some(format!("That is {MAX_MIXES} mixes, the most Duetport keeps. Delete one to make another."));
            return None;
        }
        let id = self.new_id();
        let name = self.free_name(name, None);
        self.mixes.push(Mix { id, name, items: Vec::new() });
        for s in songs {
            self.add(id, s);
        }
        self.note = None;
        self.dirty = true;
        Some(id)
    }

    pub fn rename(&mut self, id: u32, name: &str) -> bool {
        let Some(want) = clean_name(name) else { return false };
        if self.get(id).is_none_or(|m| m.name == want) {
            return false;
        }
        let name = self.free_name(&want, Some(id));
        self.get_mut(id).unwrap().name = name;
        self.dirty = true;
        true
    }

    pub fn delete(&mut self, id: u32) -> bool {
        let n = self.mixes.len();
        self.mixes.retain(|m| m.id != id);
        if self.mixes.len() == n {
            return false;
        }
        self.open = self.open.filter(|o| *o != id);
        self.adding = self.adding.filter(|a| a.0 != id);
        self.note = None;
        self.dirty = true;
        true
    }

    pub fn has(&self, id: u32, svc: Svc, link: &str) -> bool {
        self.get(id).is_some_and(|m| m.items.iter().any(|i| i.svc == svc && i.link == link))
    }

    /// Adds a song at the end; the same song is never in a mix twice.
    pub fn add(&mut self, id: u32, n: NewItem) -> Added {
        if n.title.trim().is_empty() || n.link.is_empty() || self.get(id).is_none() {
            return Added::NoMix;
        }
        if self.has(id, n.svc, &n.link) {
            return Added::Already;
        }
        let song = self.new_id();
        let m = self.get_mut(id).unwrap();
        if m.items.len() >= MAX_SONGS {
            let full = format!("\"{}\" is full ({MAX_SONGS} songs). Remove some to add more.", m.name);
            self.note = Some(full);
            return Added::Full;
        }
        m.items.push(Item { id: song, svc: n.svc, link: n.link, title: n.title, artist: n.artist, art: n.art });
        self.note = None;
        self.dirty = true;
        if let Some(a) = self.adding.as_mut().filter(|a| a.0 == id) {
            a.1 += 1;
        }
        Added::Yes
    }

    pub fn remove(&mut self, id: u32, song: u32) -> bool {
        let Some(m) = self.get_mut(id) else { return false };
        let n = m.items.len();
        m.items.retain(|i| i.id != song);
        let gone = m.items.len() != n;
        if gone {
            self.note = None;
            self.dirty = true;
        }
        gone
    }

    /// Moves a song to position `to` (clamped to the list).
    pub fn move_to(&mut self, id: u32, song: u32, to: usize) -> bool {
        let Some(m) = self.get_mut(id) else { return false };
        let Some(from) = m.items.iter().position(|i| i.id == song) else { return false };
        let to = to.min(m.items.len() - 1);
        if from == to {
            return false;
        }
        let it = m.items.remove(from);
        m.items.insert(to, it);
        self.dirty = true;
        true
    }

    /// The songs to hand to the queue: all of them, or from `song` on.
    pub fn songs(&self, id: u32, song: Option<u32>) -> Vec<NewItem> {
        let Some(m) = self.get(id) else { return Vec::new() };
        let at = song.and_then(|s| m.items.iter().position(|i| i.id == s)).unwrap_or(0);
        m.items[at..].iter().map(|i| NewItem { svc: i.svc, link: i.link.clone(), title: i.title.clone(), artist: i.artist.clone(), art: i.art.clone() }).collect()
    }

    pub fn open(&self) -> Option<u32> {
        self.open
    }

    pub fn set_open(&mut self, id: Option<u32>) {
        self.open = id.filter(|i| self.get(*i).is_some());
        self.note = None;
    }

    /// The mix every + adds to now.
    pub fn adding(&self) -> Option<u32> {
        self.adding.map(|a| a.0)
    }

    pub fn set_adding(&mut self, id: Option<u32>) {
        self.adding = id.filter(|i| self.get(*i).is_some()).map(|i| (i, 0));
    }

    pub fn adding_name(&self) -> Option<&str> {
        self.adding.and_then(|a| self.get(a.0)).map(|m| m.name.as_str())
    }

    /// Starts reading a page; returns the id of this read.
    pub fn start_reading(&mut self, svc: Svc, title: String, total: Option<u32>) -> u32 {
        let id = self.new_id();
        self.reading = Some(Reading { svc, id, title, count: 0, total });
        self.note = None;
        id
    }

    /// A page's songs are in: they become a new mix, opened, with a word on any left out.
    pub fn finish_reading(&mut self, svc: Svc, id: u32, p: PageSongs) -> Option<u32> {
        let r = self.reading.take_if(|r| r.svc == svc && r.id == id)?;
        let label = svc.label();
        if p.songs.is_empty() {
            self.note = Some(format!("Duetport found no songs it can play on this {label} page."));
            return None;
        }
        let mix = self.create(if p.title.is_empty() { &r.title } else { &p.title }, p.songs)?;
        let got = self.get(mix)?.items.len();
        let total = p.total.map_or(got, |t| t as usize);
        self.set_open(Some(mix));
        self.note = if got >= total {
            None
        } else if got >= MAX_SONGS {
            Some(format!("These are the first {got} of {total} songs. A mix holds {MAX_SONGS}."))
        } else if p.cut {
            Some(format!("{got} of {total} songs. {label} was too slow with the rest."))
        } else {
            Some(format!("{got} of {total} songs. {label} does not let this account play the rest, or lists them twice."))
        };
        Some(mix)
    }

    /// One mix as a file of its own.
    pub fn export(&self, id: u32) -> Option<Vec<u8>> {
        serde_json::to_vec_pretty(&saved(self.get(id)?, 1)).ok()
    }

    /// Reads an exported mix. The error is for the user.
    pub fn import(&mut self, bytes: &[u8]) -> Result<u32, String> {
        let no = || "That file is not a Duetport mix.".to_string();
        if bytes.len() > MAX_FILE {
            return Err(no());
        }
        let m: SavedMix = serde_json::from_slice(bytes).map_err(|_| no())?;
        if m.format != 1 {
            return Err(if m.format > 1 { "That mix was saved by a newer Duetport.".into() } else { no() });
        }
        let total = m.songs.len();
        let songs: Vec<_> = m.songs.into_iter().filter_map(checked).collect();
        if songs.is_empty() && total > 0 {
            return Err("That file has no songs Duetport can play.".into());
        }
        let id = self.create(&m.name, songs).ok_or_else(|| self.note.clone().unwrap_or_default())?;
        self.set_open(Some(id));
        let got = self.get(id).unwrap().items.len();
        if got < total {
            self.note = Some(format!("{got} of the file's {total} songs were taken. The rest are repeats or not links Duetport knows."));
        }
        Ok(id)
    }

    /// The mixes and the open one, for the window. No links: the window never needs them.
    pub fn to_json(&self, on: &PerSvc<bool>) -> Value {
        let card = |m: &Mix| {
            let mut seen = HashSet::new();
            let art: Vec<_> = m.items.iter().filter_map(|i| Some(json!({ "svc": i.svc.key(), "art": i.art.as_ref().filter(|a| seen.insert(a.as_str()))? }))).take(4).collect();
            let svcs: Vec<_> = Svc::ALL.into_iter().filter(|s| m.items.iter().any(|i| i.svc == *s)).map(Svc::key).collect();
            let off = m.items.iter().filter(|i| !on[i.svc.idx()]).count();
            json!({ "id": m.id, "name": m.name, "count": m.items.len(), "off": off, "art": art, "svcs": svcs })
        };
        let open = self.open.and_then(|id| self.get(id)).map(|m| {
            let mut v = card(m);
            v["items"] = m
                .items
                .iter()
                .map(|i| json!({ "id": i.id, "svc": i.svc.key(), "title": i.title, "artist": i.artist, "art": i.art, "off": !on[i.svc.idx()] }))
                .collect();
            v
        });
        json!({ "list": self.mixes.iter().map(card).collect::<Vec<_>>(), "open": open, "note": self.note, "max": MAX_SONGS })
    }

    /// The small part that goes with every state: what the dock and the mini player show.
    /// `playing`: the song in the bar, to mark the mixes that have it.
    pub fn state_json(&self, playing: Option<(Svc, &str)>) -> Value {
        json!({
            "pick": self.pick,
            "adding": self.adding.and_then(|(id, n)| Some(json!({ "id": id, "name": self.get(id)?.name, "n": n }))),
            "reading": self.reading.as_ref().map(|r| json!({ "svc": r.svc.key(), "title": r.title, "count": r.count, "total": r.total })),
            "page": self.page.as_ref().map(|(s, t, n)| json!({ "svc": s.key(), "title": t, "total": n })),
            "has": playing.filter(|_| self.pick).map(|(s, l)| self.mixes.iter().filter(|m| self.has(m.id, s, l)).map(|m| m.id).collect::<Vec<_>>()).unwrap_or_default(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(svc: Svc, k: usize) -> NewItem {
        let link = match svc {
            Svc::Ytm => format!("watch?v=vid{k:08}"),
            Svc::Spotify => format!("/track/spot{k:08}"),
            Svc::SoundCloud => format!("/artist/song-{k}"),
        };
        NewItem { svc, link, title: format!("Song {k}"), artist: "A".into(), art: Some(format!("https://i.example/{k}.jpg")) }
    }

    fn titles(m: &Mixes, id: u32) -> Vec<&str> {
        m.get(id).unwrap().items.iter().map(|i| i.title.as_str()).collect()
    }

    #[test]
    fn makes_names_and_edits_mixes() {
        let mut m = Mixes::default();
        let a = m.create("  Road \n trip ", vec![n(Svc::Ytm, 1), n(Svc::Spotify, 1), n(Svc::SoundCloud, 1), n(Svc::Ytm, 1)]).unwrap();
        assert_eq!((m.get(a).unwrap().name.as_str(), m.get(a).unwrap().items.len()), ("Road trip", 3), "tidied name, the same song once");
        let b = m.create("road trip", vec![]).unwrap();
        assert_eq!(m.get(b).unwrap().name, "road trip 2");
        assert_eq!(m.get(m.list()[1].id).unwrap().id, b);
        assert!(m.rename(b, "Night") && !m.rename(b, "Night") && !m.rename(b, "  ") && !m.rename(999, "x"));
        assert_eq!(m.add(b, n(Svc::Ytm, 7)), Added::Yes);
        assert_eq!(m.add(b, n(Svc::Ytm, 7)), Added::Already);
        assert_eq!(m.add(999, n(Svc::Ytm, 7)), Added::NoMix);
        assert_eq!(m.add(b, NewItem { title: " ".into(), ..n(Svc::Ytm, 8) }), Added::NoMix, "needs a title");

        let last = m.get(a).unwrap().items[2].id;
        assert!(m.move_to(a, last, 0) && !m.move_to(a, last, 0) && !m.move_to(a, 999, 0));
        assert_eq!(m.songs(a, None).iter().map(|s| s.svc).collect::<Vec<_>>(), [Svc::SoundCloud, Svc::Ytm, Svc::Spotify]);
        let mid = m.get(a).unwrap().items[1].id;
        assert_eq!(m.songs(a, Some(mid)).len(), 2, "from that song on");
        assert!(m.move_to(a, last, 99) && m.remove(a, mid) && !m.remove(a, mid));
        assert_eq!(titles(&m, a).len(), 2);

        m.set_open(Some(a));
        m.set_adding(Some(a));
        assert!(m.delete(a) && !m.delete(a));
        assert_eq!((m.open(), m.adding(), m.list().len()), (None, None, 1), "nothing points at a deleted mix");
    }

    #[test]
    fn limits_say_why() {
        let mut m = Mixes::default();
        let id = m.create("Big", (0..MAX_SONGS + 5).map(|k| n(Svc::Ytm, k)).collect()).unwrap();
        assert_eq!(m.get(id).unwrap().items.len(), MAX_SONGS);
        assert_eq!(m.add(id, n(Svc::Spotify, 1)), Added::Full);
        assert!(m.note.as_deref().unwrap().contains("full"));
        while m.list().len() < MAX_MIXES {
            m.create("x", vec![]).unwrap();
        }
        assert_eq!(m.create("one too many", vec![]), None);
        assert!(m.note.as_deref().unwrap().contains("100 mixes"));
        assert_eq!(clean_name(&"é".repeat(500)).unwrap().chars().count(), MAX_NAME);
    }

    #[test]
    fn adding_counts_what_was_added() {
        let mut m = Mixes::default();
        let id = m.create("A", vec![n(Svc::Ytm, 1)]).unwrap();
        m.set_adding(Some(id));
        m.add(id, n(Svc::Ytm, 1));
        m.add(id, n(Svc::Ytm, 2));
        let s = m.state_json(None);
        assert_eq!((s["adding"]["name"].as_str(), s["adding"]["n"].as_u64()), (Some("A"), Some(1)));
        m.pick = true;
        assert_eq!(m.state_json(Some((Svc::Ytm, "watch?v=vid00000002")))["has"], json!([id]));
        m.set_adding(Some(999));
        assert_eq!(m.adding_name(), None);
    }

    #[test]
    fn saved_and_loaded() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("mixes.json");
        assert_eq!(Mixes::load(&p).1, LoadNote::Missing);
        let mut m = Mixes::default();
        let id = m.create("Road trip", vec![n(Svc::Ytm, 1), n(Svc::Spotify, 2), n(Svc::SoundCloud, 3)]).unwrap();
        m.create("Empty", vec![]);
        m.save(&p).unwrap();
        assert!(!m.dirty);
        let (l, note) = Mixes::load(&p);
        assert_eq!((note, l.dirty, l.list().len()), (LoadNote::Loaded, false, 2));
        assert_eq!(l.songs(l.list()[0].id, None), m.songs(id, None));
        std::fs::write(&p, "{ not json").unwrap();
        let (l, note) = Mixes::load(&p);
        assert!(l.list().is_empty() && matches!(note, LoadNote::MovedAside(b) if b.exists()));
        // A song that is not a service's own link never gets in, wherever the file came from.
        std::fs::write(&p, r#"{"mixes":[{"name":"X","songs":[{"svc":"ytm","link":"https://evil.example/","title":"T"},{"svc":"nope","link":"watch?v=abcdefghijk","title":"T"},{"svc":"ytm","link":"watch?v=abcdefghijk","title":"T","art":"file:///c:/x"}]}]}"#).unwrap();
        let (l, _) = Mixes::load(&p);
        assert_eq!(l.songs(l.list()[0].id, None), [NewItem { svc: Svc::Ytm, link: "watch?v=abcdefghijk".into(), title: "T".into(), artist: String::new(), art: None }]);
    }

    #[test]
    fn exported_and_imported() {
        let mut m = Mixes::default();
        let id = m.create("Road trip", vec![n(Svc::Ytm, 1), n(Svc::SoundCloud, 3)]).unwrap();
        let file = m.export(id).unwrap();
        let back = m.import(&file).unwrap();
        assert_eq!((m.get(back).unwrap().name.as_str(), m.open()), ("Road trip 2", Some(back)));
        assert_eq!(m.songs(back, None), m.songs(id, None));
        assert!(m.import(b"[]").unwrap_err().contains("not a Duetport mix"));
        assert!(m.import(br#"{"name":"x","songs":[]}"#).is_err(), "some other JSON");
        assert!(m.import(br#"{"duetportMix":2,"name":"x","songs":[]}"#).unwrap_err().contains("newer"));
        assert!(m.import(br#"{"duetportMix":1,"name":"x","songs":[{"svc":"ytm","link":"javascript:1","title":"t"}]}"#).unwrap_err().contains("no songs"));
        let some = br#"{"duetportMix":1,"name":"x","songs":[{"svc":"ytm","link":"javascript:1","title":"t"},{"svc":"spotify","link":"/track/abcdefgh?si=1","title":"t"}]}"#;
        m.import(some).unwrap();
        assert!(m.note.as_deref().unwrap().starts_with("1 of the file's 2"));
        assert!(m.import(&vec![b' '; MAX_FILE + 1]).is_err());
        let _ = m.export(999).is_none();
    }

    #[test]
    fn a_page_becomes_a_mix() {
        let mut m = Mixes::default();
        let old = m.start_reading(Svc::Spotify, "Top Hits".into(), Some(3));
        let id = m.start_reading(Svc::Spotify, "Top Hits".into(), Some(3));
        let songs = |k: usize| PageSongs { title: String::new(), total: Some(3), songs: (0..k).map(|i| n(Svc::Spotify, i)).collect(), cut: false };
        assert_eq!(m.finish_reading(Svc::Spotify, old, songs(3)), None, "an answer to a stopped read");
        assert_eq!(m.finish_reading(Svc::Ytm, id, songs(3)), None, "another service's");
        let mix = m.finish_reading(Svc::Spotify, id, songs(3)).unwrap();
        assert_eq!((m.get(mix).unwrap().name.as_str(), m.open(), m.note.clone(), m.reading.is_none()), ("Top Hits", Some(mix), None, true));
        let id = m.start_reading(Svc::Spotify, "T".into(), None);
        m.finish_reading(Svc::Spotify, id, songs(2)).unwrap();
        assert!(m.note.as_deref().unwrap().starts_with("2 of 3 songs"));
        let id = m.start_reading(Svc::Spotify, "T".into(), None);
        assert_eq!(m.finish_reading(Svc::Spotify, id, songs(0)), None);
        assert!(m.note.as_deref().unwrap().contains("no songs"));
    }

    #[test]
    fn the_window_gets_no_links() {
        let mut m = Mixes::default();
        let id = m.create("A", vec![n(Svc::Ytm, 1), n(Svc::Spotify, 2)]).unwrap();
        m.set_open(Some(id));
        let v = m.to_json(&[true, false, true]);
        assert_eq!((v["list"][0]["count"].as_u64(), v["list"][0]["off"].as_u64()), (Some(2), Some(1)));
        assert_eq!((v["open"]["items"][1]["off"].as_bool(), v["open"]["svcs"].clone()), (Some(true), json!(["ytm", "spotify"])));
        assert!(!v.to_string().contains("watch?v=") && !v.to_string().contains("/track/"));
    }
}
