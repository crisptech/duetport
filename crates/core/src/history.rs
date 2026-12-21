//! Listening history: what played, for how long, kept only on this PC (`history.json`).
//!
//! The app reports listening time for the track that owns the bar while it plays here (not ads,
//! not a remote device): `begin` when the track changes, then `listen` with the seconds since the
//! last call. A play is listed (Jump back in) once it reaches `LISTED_SECS`, and counts as a play
//! in the stats at `COUNTED_SECS` or half the track, whichever comes first. The oldest plays past
//! `MAX_PLAYS` are dropped, their time kept in running totals so "All time" stays right.

use crate::protocol::Track;
use crate::store::{self, LoadNote};
use crate::svc::{PerSvc, Svc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::Path;

pub const LISTED_SECS: f64 = 5.0;
pub const COUNTED_SECS: f64 = 30.0;
pub const MAX_PLAYS: usize = 5000;
/// How many recent tracks Home can show.
pub const RECENT: usize = 12;
/// How many top artists and songs.
pub const TOP: usize = 5;
pub const WEEK_SECS: u64 = 7 * 24 * 3600;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Play {
    /// Unix seconds when it started.
    pub at: u64,
    pub svc: Svc,
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub album: String,
    #[serde(default)]
    pub art: Option<String>,
    /// The service's own link to the track (`watch?v=..`, `/track/..`), to play it again.
    #[serde(default)]
    pub link: Option<String>,
    /// Seconds listened.
    pub secs: f64,
    #[serde(default)]
    pub dur: Option<f64>,
}

impl Play {
    pub fn counted(&self) -> bool {
        self.secs >= COUNTED_SECS || self.dur.is_some_and(|d| d > 0.0 && self.secs >= d / 2.0)
    }
}

/// Listening time and plays of plays no longer kept.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Dropped {
    pub ytm_secs: f64,
    pub spotify_secs: f64,
    #[serde(default)]
    pub soundcloud_secs: f64,
    pub plays: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct History {
    #[serde(default)]
    plays: Vec<Play>,
    #[serde(default)]
    dropped: Dropped,
    /// The play being listened to; joins `plays` once it reaches LISTED_SECS.
    #[serde(skip)]
    current: Option<Play>,
    /// `current` is the last entry of `plays`.
    #[serde(skip)]
    listed: bool,
    #[serde(skip)]
    pub dirty: bool,
}

/// One range of the stats, ready for the frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stats {
    pub secs: f64,
    pub plays: u64,
    pub per_svc: PerSvc<f64>,
    pub artists: Vec<(String, f64)>,
    pub songs: Vec<TopSong>,
    pub albums: Vec<TopAlbum>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TopSong {
    pub svc: Svc,
    pub title: String,
    pub artist: String,
    pub plays: u64,
    /// The song's own address in its service (the latest one seen), to play it again.
    pub link: Option<String>,
}

/// An album, by its name and first artist, across services.
#[derive(Clone, Debug, PartialEq)]
pub struct TopAlbum {
    pub title: String,
    pub artist: String,
    pub secs: f64,
    pub art: Option<String>,
}

/// Songs are told apart by service, title and artist (case ignored).
type SongKey = (Svc, String, String);

struct SongTally {
    svc: Svc,
    title: String,
    artist: String,
    plays: u64,
    secs: f64,
    link: Option<String>,
}

impl History {
    pub fn load(path: &Path) -> (History, LoadNote) {
        let (h, note) = store::load::<History>(path);
        let mut h = h.unwrap_or_default();
        h.plays.retain(|p| !p.title.is_empty() && p.secs.is_finite() && p.secs >= 0.0);
        (h, note)
    }

    pub fn save(&mut self, path: &Path) -> std::io::Result<()> {
        store::save(path, self, false)?;
        self.dirty = false;
        Ok(())
    }

    pub fn len(&self) -> usize {
        self.plays.len()
    }

    pub fn is_empty(&self) -> bool {
        self.plays.is_empty()
    }

    pub fn plays(&self) -> &[Play] {
        &self.plays
    }

    /// A new track starts (or the same one again from the top).
    pub fn begin(&mut self, svc: Svc, t: &Track, dur: Option<f64>, now: u64) {
        self.current = Some(Play {
            at: now,
            svc,
            title: t.title.clone(),
            artist: t.artist.clone(),
            album: t.album.clone(),
            art: t.artwork.clone(),
            link: t.link.clone(),
            secs: 0.0,
            dur,
        });
        self.listed = false;
    }

    /// Stops adding time to the current play (paused for good, history turned off, quit).
    pub fn end(&mut self) {
        self.current = None;
        self.listed = false;
    }

    /// The track that `listen` adds time to.
    pub fn current(&self) -> Option<&Play> {
        self.current.as_ref()
    }

    /// Adds `dt` seconds to the current play; takes the page's latest link and a duration
    /// learned late.
    /// Returns true when what Home shows changed (a play got listed or started to count).
    pub fn listen(&mut self, dt: f64, link: Option<&str>, dur: Option<f64>) -> bool {
        let Some(cur) = &mut self.current else { return false };
        if !(dt.is_finite() && dt > 0.0) {
            return false;
        }
        let was_counted = cur.counted();
        cur.secs += dt.min(5.0);
        // The latest link wins: at a track change a page can still report the previous one.
        if let Some(l) = link {
            cur.link = Some(l.to_string());
        }
        if cur.dur.is_none() {
            cur.dur = dur;
        }
        let counted = cur.counted();
        if self.listed {
            if let Some(last) = self.plays.last_mut() {
                *last = cur.clone();
            }
            self.dirty = true;
            return counted != was_counted;
        }
        if cur.secs >= LISTED_SECS {
            self.plays.push(cur.clone());
            self.listed = true;
            self.dirty = true;
            self.trim();
            return true;
        }
        false
    }

    fn trim(&mut self) {
        if self.plays.len() <= MAX_PLAYS {
            return;
        }
        let n = self.plays.len() - MAX_PLAYS;
        for p in self.plays.drain(..n) {
            match p.svc {
                Svc::Ytm => self.dropped.ytm_secs += p.secs,
                Svc::Spotify => self.dropped.spotify_secs += p.secs,
                Svc::SoundCloud => self.dropped.soundcloud_secs += p.secs,
            }
            if p.counted() {
                self.dropped.plays += 1;
            }
        }
    }

    pub fn clear(&mut self) {
        *self = History { dirty: true, ..History::default() };
    }

    /// Latest first, one entry per track.
    pub fn recent(&self, n: usize) -> Vec<&Play> {
        let mut seen = std::collections::HashSet::new();
        self.plays
            .iter()
            .rev()
            .filter(|p| seen.insert((p.svc, p.title.to_lowercase(), p.artist.to_lowercase())))
            .take(n)
            .collect()
    }

    /// Plays that started at or after `since` (unix seconds); 0 for all time.
    pub fn stats(&self, since: u64) -> Stats {
        let mut s = Stats::default();
        if since == 0 {
            s.per_svc = [self.dropped.ytm_secs, self.dropped.spotify_secs, self.dropped.soundcloud_secs];
            s.secs = s.per_svc.iter().sum();
            s.plays = self.dropped.plays;
        }
        let mut artists: HashMap<String, (String, f64)> = HashMap::new();
        let mut songs: HashMap<SongKey, SongTally> = HashMap::new();
        let mut albums: HashMap<(String, String), TopAlbum> = HashMap::new();
        for p in self.plays.iter().filter(|p| p.at >= since) {
            s.secs += p.secs;
            s.per_svc[p.svc.idx()] += p.secs;
            // Several artists ("A, B" or "A & B") count for the first one named.
            let artist = p.artist.split([',', '&']).next().unwrap_or("").trim();
            if !artist.is_empty() {
                artists.entry(artist.to_lowercase()).or_insert_with(|| (artist.to_string(), 0.0)).1 += p.secs;
            }
            let album = p.album.trim();
            if !album.is_empty() {
                let e = albums.entry((album.to_lowercase(), artist.to_lowercase())).or_insert_with(|| TopAlbum {
                    title: album.to_string(),
                    artist: artist.to_string(),
                    secs: 0.0,
                    art: None,
                });
                e.secs += p.secs;
                // Plays are oldest first: the newest artwork wins.
                if p.art.is_some() {
                    e.art.clone_from(&p.art);
                }
            }
            let e = songs.entry((p.svc, p.title.to_lowercase(), p.artist.to_lowercase())).or_insert_with(|| SongTally {
                svc: p.svc,
                title: p.title.clone(),
                artist: p.artist.clone(),
                plays: 0,
                secs: 0.0,
                link: None,
            });
            e.secs += p.secs;
            if p.link.is_some() {
                e.link.clone_from(&p.link);
            }
            if p.counted() {
                s.plays += 1;
                e.plays += 1;
            }
        }
        let mut a: Vec<(String, f64)> = artists.into_values().collect();
        a.sort_by(|x, y| y.1.total_cmp(&x.1).then_with(|| x.0.cmp(&y.0)));
        a.truncate(TOP);
        s.artists = a;
        let mut t: Vec<SongTally> = songs.into_values().filter(|v| v.plays > 0).collect();
        t.sort_by(|x, y| y.plays.cmp(&x.plays).then_with(|| y.secs.total_cmp(&x.secs)).then_with(|| x.title.cmp(&y.title)));
        s.songs = t.into_iter().take(TOP).map(|v| TopSong { svc: v.svc, title: v.title, artist: v.artist, plays: v.plays, link: v.link }).collect();
        let mut b: Vec<TopAlbum> = albums.into_values().collect();
        b.sort_by(|x, y| y.secs.total_cmp(&x.secs).then_with(|| x.title.cmp(&y.title)));
        b.truncate(TOP);
        s.albums = b;
        s
    }

    /// What Home shows, as JSON for the frame.
    pub fn to_json(&self, on: bool, now: u64) -> Value {
        let stats = |since: u64| {
            let s = self.stats(since);
            let mut v = json!({
                "secs": s.secs.round(),
                "plays": s.plays,
                "artists": s.artists.iter().map(|(name, secs)| json!({ "name": name, "secs": secs.round() })).collect::<Vec<_>>(),
                "songs": s.songs.iter().map(|t| json!({ "svc": t.svc.key(), "title": t.title, "artist": t.artist, "plays": t.plays, "link": t.link })).collect::<Vec<_>>(),
                "albums": s.albums.iter().map(|a| json!({ "title": a.title, "artist": a.artist, "secs": a.secs.round(), "art": a.art })).collect::<Vec<_>>(),
            });
            for svc in Svc::ALL {
                v[svc.key()] = json!(s.per_svc[svc.idx()].round());
            }
            v
        };
        json!({
            "history": on,
            "plays": self.plays.len(),
            "recent": self.recent(RECENT).iter().filter(|p| p.link.is_some()).map(|p| json!({
                "svc": p.svc.key(), "title": p.title, "artist": p.artist, "art": p.art, "link": p.link,
            })).collect::<Vec<_>>(),
            "stats": { "week": stats(now.saturating_sub(WEEK_SECS)), "all": stats(0) },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(title: &str, artist: &str) -> Track {
        Track { title: title.into(), artist: artist.into(), link: Some(format!("watch?v={}", title.replace(' ', ""))), ..Default::default() }
    }

    /// Plays `title` for `secs` seconds in 1 s steps.
    fn play(h: &mut History, svc: Svc, title: &str, artist: &str, secs: u32, at: u64) {
        h.begin(svc, &t(title, artist), Some(200.0), at);
        for _ in 0..secs {
            h.listen(1.0, None, None);
        }
    }

    #[test]
    fn listed_after_five_seconds_counted_after_thirty_or_half() {
        let mut h = History::default();
        h.begin(Svc::Ytm, &t("Song", "Band"), Some(40.0), 100);
        for _ in 0..4 {
            assert!(!h.listen(1.0, None, None));
        }
        assert!(h.is_empty(), "not listed before 5 s");
        assert!(h.listen(1.0, None, None), "listed at 5 s");
        assert_eq!(h.len(), 1);
        assert!(!h.plays()[0].counted());
        let mut changed = false;
        for _ in 0..15 {
            changed |= h.listen(1.0, None, None);
        }
        assert!(changed && h.plays()[0].counted(), "half of a 40 s track counts");
        assert_eq!(h.plays()[0].secs, 20.0);
        h.begin(Svc::Ytm, &t("Long", "Band"), Some(600.0), 200);
        for _ in 0..29 {
            h.listen(1.0, None, None);
        }
        assert!(!h.plays()[1].counted());
        h.listen(1.0, None, None);
        assert!(h.plays()[1].counted(), "30 s counts for a long track");
    }

    #[test]
    fn skipped_tracks_are_not_listed_and_bad_steps_are_ignored() {
        let mut h = History::default();
        play(&mut h, Svc::Spotify, "Skipped", "X", 3, 1);
        assert!(h.is_empty());
        h.begin(Svc::Spotify, &t("A", "X"), None, 2);
        h.listen(f64::NAN, None, None);
        h.listen(-4.0, None, None);
        h.listen(3600.0, None, None); // a stalled clock is capped at 5 s per step
        assert_eq!(h.current().unwrap().secs, 5.0);
        h.end();
        assert!(!h.listen(10.0, None, None), "nothing after end");
    }

    #[test]
    fn late_link_and_duration_are_filled_in() {
        let mut h = History::default();
        let mut tr = t("A", "B");
        tr.link = None;
        h.begin(Svc::Spotify, &tr, None, 1);
        h.listen(1.0, Some("/track/previous1"), None);
        for _ in 0..5 {
            h.listen(1.0, Some("/track/abc123"), Some(10.0));
        }
        h.listen(1.0, None, None);
        assert_eq!(h.plays()[0].link.as_deref(), Some("/track/abc123"), "the latest link, kept when none is reported");
        assert!(h.plays()[0].counted(), "6 of 10 s");
    }

    #[test]
    fn recent_is_newest_first_one_per_track() {
        let mut h = History::default();
        play(&mut h, Svc::Ytm, "One", "A", 6, 1);
        play(&mut h, Svc::Spotify, "Two", "B", 6, 2);
        play(&mut h, Svc::Ytm, "One", "A", 6, 3);
        play(&mut h, Svc::Spotify, "One", "A", 6, 4);
        let r: Vec<(Svc, &str)> = h.recent(10).iter().map(|p| (p.svc, p.title.as_str())).collect();
        assert_eq!(r, [(Svc::Spotify, "One"), (Svc::Ytm, "One"), (Svc::Spotify, "Two")]);
        assert_eq!(h.recent(1).len(), 1);
    }

    #[test]
    fn top_albums_join_services_by_name_and_first_artist() {
        let mut h = History::default();
        let mut on = |svc: Svc, title: &str, artist: &str, album: &str, art: Option<&str>, secs: u32, at: u64| {
            let tr = Track { title: title.into(), artist: artist.into(), album: album.into(), artwork: art.map(Into::into), ..Default::default() };
            h.begin(svc, &tr, Some(200.0), at);
            for _ in 0..secs {
                h.listen(1.0, None, None);
            }
        };
        on(Svc::Ytm, "One", "Band, Guest", "Record", Some("https://i/old.jpg"), 40, 1);
        on(Svc::Spotify, "Two", "Band", "RECORD", Some("https://i/new.jpg"), 30, 2);
        on(Svc::Spotify, "Three", "Band", "Record", None, 10, 3);
        on(Svc::Spotify, "Solo", "Other", "Record", None, 50, 4);
        on(Svc::SoundCloud, "Upload", "Someone", "", None, 90, 5);
        let s = h.stats(0);
        assert_eq!(s.albums.len(), 2, "same name by another artist is another album; no album, no entry");
        assert_eq!((s.albums[0].title.as_str(), s.albums[0].artist.as_str(), s.albums[0].secs), ("Record", "Band", 80.0));
        assert_eq!(s.albums[0].art.as_deref(), Some("https://i/new.jpg"), "the newest artwork, not lost to a play without one");
        assert_eq!((s.albums[1].artist.as_str(), s.albums[1].secs), ("Other", 50.0));
        let j = h.to_json(true, 10);
        assert_eq!(j["stats"]["all"]["albums"][0]["title"], "Record");
    }

    #[test]
    fn stats_per_range_service_artist_and_song() {
        let mut h = History::default();
        let now = 10 * WEEK_SECS;
        play(&mut h, Svc::Ytm, "Old", "Gone", 40, now - 2 * WEEK_SECS);
        play(&mut h, Svc::Ytm, "Hit", "Band, Guest", 40, now - 100);
        play(&mut h, Svc::Spotify, "Hit", "Band", 60, now - 50);
        play(&mut h, Svc::Spotify, "Hit", "Band", 35, now - 10);
        play(&mut h, Svc::Spotify, "Short", "Other", 10, now - 5);
        let w = h.stats(now - WEEK_SECS);
        assert_eq!(w.secs, 145.0);
        assert_eq!(w.per_svc, [40.0, 105.0, 0.0]);
        assert_eq!(w.plays, 3, "the 10 s play is listed, not counted");
        assert_eq!(w.artists[0], ("Band".to_string(), 135.0), "'Band, Guest' counts for Band");
        assert_eq!(w.artists[1], ("Other".to_string(), 10.0));
        assert_eq!((w.songs[0].svc, w.songs[0].title.as_str(), w.songs[0].artist.as_str(), w.songs[0].plays), (Svc::Spotify, "Hit", "Band", 2));
        assert_eq!(w.songs[0].link.as_deref(), Some("watch?v=Hit"), "a top song can be played again");
        assert_eq!(w.songs.len(), 2, "songs never counted are left out");
        assert!(w.albums.is_empty(), "plays without an album make no album");
        let all = h.stats(0);
        assert_eq!((all.secs, all.plays), (185.0, 4));
        let j = h.to_json(true, now);
        assert_eq!(j["stats"]["week"]["spotify"], 105.0);
        assert_eq!(j["recent"][0]["title"], "Short");
        assert_eq!(j["history"], true);
    }

    #[test]
    fn capped_with_running_totals() {
        let mut h = History::default();
        for i in 0..(MAX_PLAYS + 3) {
            play(&mut h, if i % 2 == 0 { Svc::Ytm } else { Svc::Spotify }, &format!("S{i}"), "A", 31, i as u64);
        }
        assert_eq!(h.len(), MAX_PLAYS);
        assert_eq!(h.plays()[0].title, "S3", "oldest dropped first");
        let all = h.stats(0);
        assert_eq!(all.plays, (MAX_PLAYS + 3) as u64);
        assert_eq!(all.secs, 31.0 * (MAX_PLAYS + 3) as f64);
        assert_eq!(h.dropped.ytm_secs, 62.0);
    }

    #[test]
    fn saves_loads_clears_and_moves_a_bad_file_aside() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("history.json");
        let mut h = History::default();
        play(&mut h, Svc::Ytm, "Keep", "Me", 31, 7);
        assert!(h.dirty);
        h.save(&p).unwrap();
        assert!(!h.dirty);
        assert!(!d.path().join("history.json.tmp").exists());
        let (back, note) = History::load(&p);
        assert_eq!(note, LoadNote::Loaded);
        assert_eq!(back.plays(), h.plays());
        h.clear();
        assert!(h.is_empty() && h.dirty && h.stats(0).secs == 0.0);
        std::fs::write(&p, b"{ broken").unwrap();
        let (fresh, note) = History::load(&p);
        assert!(fresh.is_empty());
        assert_eq!(note, LoadNote::MovedAside(d.path().join("history.json.bad")));
        assert_eq!(std::fs::read(d.path().join("history.json.bad")).unwrap(), b"{ broken");
    }

    #[test]
    fn junk_entries_are_dropped_on_load() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("history.json");
        std::fs::write(&p, br#"{"plays":[{"at":1,"svc":"ytm","title":"","secs":9},{"at":1,"svc":"napster","title":"x","secs":9}]}"#).unwrap();
        let (h, note) = History::load(&p);
        assert!(h.is_empty(), "an unknown service makes the file unreadable: moved aside");
        assert!(matches!(note, LoadNote::MovedAside(_)));
        std::fs::write(&p, br#"{"plays":[{"at":1,"svc":"ytm","title":"","secs":9},{"at":1,"svc":"spotify","title":"ok","secs":9}],"later":true}"#).unwrap();
        let (h, _) = History::load(&p);
        assert_eq!(h.len(), 1, "an untitled play is dropped");
    }

    #[test]
    fn a_file_saved_by_0_7_0_keeps_its_plays_and_totals() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("history.json");
        let old = r#"{"plays":[{"at":1000,"svc":"ytm","title":"A","artist":"B","album":"","art":null,"link":"watch?v=abcdefghijk","secs":40.0,"dur":200.0},
            {"at":2000,"svc":"spotify","title":"C","artist":"D","album":"","art":null,"link":"/track/abcdefgh","secs":60.0,"dur":null}],
            "dropped":{"ytm_secs":100.0,"spotify_secs":200.0,"plays":9}}"#;
        std::fs::write(&p, old).unwrap();
        let (h, note) = History::load(&p);
        assert_eq!(note, LoadNote::Loaded);
        assert_eq!(h.len(), 2);
        let s = h.stats(0);
        assert_eq!((s.secs, s.per_svc), (400.0, [140.0, 260.0, 0.0]));
    }
}
