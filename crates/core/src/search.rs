//! Search in both services at once.
//!
//! The frame sends a query; each service view runs it on its own search page (the site's own search,
//! in place, so playback keeps going) and sends back what that page lists. This module keeps the
//! state of one search: the query, an id so late answers from an older search are dropped, and per
//! service whether it is still searching, what it found, or why it failed.

use crate::svc::Svc;
use serde_json::{Value, json};

/// Longest query we pass on, in characters.
pub const MAX_QUERY: usize = 200;
/// Most results kept per service.
pub const MAX_HITS: usize = 20;
/// A service that has not answered by then is shown as failed.
pub const TIMEOUT_MS: u64 = 15_000;

/// Trims, collapses runs of whitespace, drops control characters and caps the length.
/// `None` when nothing is left.
pub fn clean_query(s: &str) -> Option<String> {
    let mut out = String::new();
    for word in s.split(|c: char| c.is_whitespace() || c.is_control()).filter(|w| !w.is_empty()) {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    let out: String = out.chars().take(MAX_QUERY).collect();
    let out = out.trim_end().to_string();
    (!out.is_empty()).then_some(out)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Song,
    Video,
    Album,
    Artist,
    Playlist,
    Podcast,
    Episode,
    Audiobook,
    Profile,
    Other,
}

impl Kind {
    /// From an adapter's kind name or a service's own label ("Song", "Single", "Show"...).
    pub fn from_label(s: &str) -> Kind {
        match s.trim().to_ascii_lowercase().as_str() {
            "song" | "track" => Kind::Song,
            "video" => Kind::Video,
            "album" | "single" | "ep" => Kind::Album,
            "artist" => Kind::Artist,
            "playlist" => Kind::Playlist,
            "podcast" | "show" => Kind::Podcast,
            "episode" => Kind::Episode,
            "audiobook" => Kind::Audiobook,
            "profile" | "user" => Kind::Profile,
            _ => Kind::Other,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Kind::Song => "song",
            Kind::Video => "video",
            Kind::Album => "album",
            Kind::Artist => "artist",
            Kind::Playlist => "playlist",
            Kind::Podcast => "podcast",
            Kind::Episode => "episode",
            Kind::Audiobook => "audiobook",
            Kind::Profile => "profile",
            Kind::Other => "other",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Kind::Song => "Song",
            Kind::Video => "Video",
            Kind::Album => "Album",
            Kind::Artist => "Artist",
            Kind::Playlist => "Playlist",
            Kind::Podcast => "Podcast",
            Kind::Episode => "Episode",
            Kind::Audiobook => "Audiobook",
            Kind::Profile => "Profile",
            Kind::Other => "",
        }
    }
}

/// One result as the service's page lists it. `idx` is the adapter's own handle for it, used to
/// open it later; it means nothing outside the search it came from.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub kind: Kind,
    pub title: String,
    pub subtitle: String,
    pub art: Option<String>,
    pub idx: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Side {
    Idle,
    Searching,
    Done(Vec<Hit>),
    Failed(String),
}

#[derive(Clone, Debug)]
pub struct Search {
    pub open: bool,
    id: u32,
    query: String,
    started_ms: u64,
    sides: [Side; 2],
    took_ms: [Option<u64>; 2],
}

impl Default for Search {
    fn default() -> Self {
        Search { open: false, id: 0, query: String::new(), started_ms: 0, sides: [Side::Idle, Side::Idle], took_ms: [None, None] }
    }
}

impl Search {
    pub fn id(&self) -> u32 {
        self.id
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn side(&self, svc: Svc) -> &Side {
        &self.sides[svc.idx()]
    }

    pub fn took_ms(&self, svc: Svc) -> Option<u64> {
        self.took_ms[svc.idx()]
    }

    /// Starts a new search in both services; answers to earlier ones are dropped from now on.
    pub fn start(&mut self, query: String, now_ms: u64) -> u32 {
        self.id = self.id.wrapping_add(1).max(1);
        self.query = query;
        self.started_ms = now_ms;
        self.sides = [Side::Searching, Side::Searching];
        self.took_ms = [None, None];
        self.id
    }

    pub fn searching(&self, svc: Svc) -> bool {
        self.sides[svc.idx()] == Side::Searching
    }

    pub fn any_searching(&self) -> bool {
        Svc::ALL.into_iter().any(|s| self.searching(s))
    }

    /// A service's answer. Returns true when it was taken (current search, still waiting on it).
    pub fn answer(&mut self, svc: Svc, id: u32, outcome: Result<Vec<Hit>, String>, now_ms: u64) -> bool {
        if id != self.id || !self.searching(svc) {
            return false;
        }
        self.sides[svc.idx()] = match outcome {
            Ok(mut hits) => {
                hits.truncate(MAX_HITS);
                Side::Done(hits)
            }
            Err(e) => Side::Failed(e),
        };
        self.took_ms[svc.idx()] = Some(now_ms.saturating_sub(self.started_ms));
        true
    }

    /// Marks services that took too long as failed. Returns true when something changed.
    pub fn check_timeouts(&mut self, now_ms: u64) -> bool {
        if now_ms.saturating_sub(self.started_ms) < TIMEOUT_MS {
            return false;
        }
        let mut changed = false;
        for s in &mut self.sides {
            if *s == Side::Searching {
                *s = Side::Failed("No answer from the page".into());
                changed = true;
            }
        }
        changed
    }

    /// The result the frame asked to open, if it belongs to the current search.
    pub fn hit(&self, svc: Svc, id: u32, idx: u32) -> Option<&Hit> {
        if id != self.id {
            return None;
        }
        match &self.sides[svc.idx()] {
            Side::Done(hits) => hits.iter().find(|h| h.idx == idx),
            _ => None,
        }
    }

    pub fn to_json(&self) -> Value {
        let side = |s: Svc| {
            let (status, items, error) = match &self.sides[s.idx()] {
                Side::Idle => ("idle", Vec::new(), None),
                Side::Searching => ("searching", Vec::new(), None),
                Side::Done(h) if h.is_empty() => ("empty", Vec::new(), None),
                Side::Done(h) => (
                    "done",
                    h.iter()
                        .map(|h| json!({ "kind": h.kind.key(), "label": h.kind.label(), "title": h.title, "subtitle": h.subtitle, "art": h.art, "idx": h.idx }))
                        .collect(),
                    None,
                ),
                Side::Failed(e) => ("failed", Vec::new(), Some(e.clone())),
            };
            json!({ "status": status, "items": items, "error": error, "ms": self.took_ms[s.idx()] })
        };
        json!({ "open": self.open, "id": self.id, "query": self.query, "ytm": side(Svc::Ytm), "spotify": side(Svc::Spotify) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(i: u32) -> Hit {
        Hit { kind: Kind::Song, title: format!("Song {i}"), subtitle: String::new(), art: None, idx: i }
    }

    #[test]
    fn queries_are_cleaned() {
        assert_eq!(clean_query("  hope \t xxx\n "), Some("hope xxx".into()));
        assert_eq!(clean_query("a\u{0}b"), Some("a b".into()));
        assert_eq!(clean_query("   "), None);
        assert_eq!(clean_query(""), None);
        let long = "é".repeat(500);
        assert_eq!(clean_query(&long).unwrap().chars().count(), MAX_QUERY);
        // A cut that lands after a space does not leave it dangling.
        let s = format!("{} b", "a".repeat(MAX_QUERY - 1));
        assert_eq!(clean_query(&s).unwrap(), "a".repeat(MAX_QUERY - 1));
    }

    #[test]
    fn kinds_from_service_labels() {
        assert_eq!(Kind::from_label("Song"), Kind::Song);
        assert_eq!(Kind::from_label(" single "), Kind::Album);
        assert_eq!(Kind::from_label("EP"), Kind::Album);
        assert_eq!(Kind::from_label("show"), Kind::Podcast);
        assert_eq!(Kind::from_label("Profile"), Kind::Profile);
        assert_eq!(Kind::from_label("Station"), Kind::Other);
        assert_eq!(Kind::Other.label(), "");
    }

    #[test]
    fn answers_land_on_the_current_search_only() {
        let mut s = Search::default();
        let first = s.start("one".into(), 1_000);
        assert!(s.searching(Svc::Ytm) && s.searching(Svc::Spotify));
        let second = s.start("two".into(), 2_000);
        assert_ne!(first, second);
        assert!(!s.answer(Svc::Ytm, first, Ok(vec![hit(1)]), 2_100), "late answer to an older search is dropped");
        assert!(s.searching(Svc::Ytm));
        assert!(s.answer(Svc::Ytm, second, Ok(vec![hit(1), hit(2)]), 2_900));
        assert_eq!(s.took_ms(Svc::Ytm), Some(900));
        assert!(!s.answer(Svc::Ytm, second, Ok(vec![]), 3_000), "a second answer for the same search is dropped");
        assert_eq!(s.side(Svc::Ytm), &Side::Done(vec![hit(1), hit(2)]));
        assert!(s.any_searching());
        assert!(s.answer(Svc::Spotify, second, Err("Search box not found".into()), 3_100));
        assert!(!s.any_searching());
    }

    #[test]
    fn results_are_capped() {
        let mut s = Search::default();
        let id = s.start("x".into(), 0);
        s.answer(Svc::Spotify, id, Ok((0..50).map(hit).collect()), 10);
        let Side::Done(h) = s.side(Svc::Spotify) else { panic!() };
        assert_eq!(h.len(), MAX_HITS);
    }

    #[test]
    fn slow_services_time_out() {
        let mut s = Search::default();
        let id = s.start("x".into(), 1_000);
        s.answer(Svc::Ytm, id, Ok(vec![hit(0)]), 2_000);
        assert!(!s.check_timeouts(1_000 + TIMEOUT_MS - 1));
        assert!(s.check_timeouts(1_000 + TIMEOUT_MS));
        assert!(matches!(s.side(Svc::Spotify), Side::Failed(_)));
        assert!(matches!(s.side(Svc::Ytm), Side::Done(_)), "a finished side is left alone");
        assert!(!s.check_timeouts(1_000 + TIMEOUT_MS + 5), "nothing left to time out");
    }

    #[test]
    fn opening_a_hit_needs_the_current_search_and_a_real_idx() {
        let mut s = Search::default();
        let id = s.start("x".into(), 0);
        s.answer(Svc::Ytm, id, Ok(vec![hit(3), hit(7)]), 5);
        assert_eq!(s.hit(Svc::Ytm, id, 7).map(|h| h.title.as_str()), Some("Song 7"));
        assert!(s.hit(Svc::Ytm, id, 4).is_none());
        assert!(s.hit(Svc::Ytm, id + 1, 7).is_none());
        assert!(s.hit(Svc::Spotify, id, 7).is_none(), "still searching there");
    }

    #[test]
    fn json_for_the_frame() {
        let mut s = Search { open: true, ..Default::default() };
        let id = s.start("hope".into(), 0);
        s.answer(Svc::Ytm, id, Ok(vec![]), 400);
        let j = s.to_json();
        assert_eq!(j["open"], true);
        assert_eq!(j["query"], "hope");
        assert_eq!(j["ytm"]["status"], "empty");
        assert_eq!(j["ytm"]["ms"], 400);
        assert_eq!(j["spotify"]["status"], "searching");
        s.answer(Svc::Spotify, id, Ok(vec![hit(2)]), 900);
        let j = s.to_json();
        assert_eq!(j["spotify"]["items"][0]["title"], "Song 2");
        assert_eq!(j["spotify"]["items"][0]["kind"], "song");
        assert_eq!(j["spotify"]["items"][0]["label"], "Song");
        assert_eq!(j["spotify"]["items"][0]["idx"], 2);
    }
}
