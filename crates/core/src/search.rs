//! Search in every service at once.
//!
//! The frame sends what is typed so far, as it is typed; each service view runs it on its own search
//! page (the site's own search, in place, so playback keeps going) and sends back what that page
//! lists. A page sends results as soon as they appear (`Partial`) and again once its list has
//! settled (`Done`).
//!
//! Live search: each service has at most one search in flight. A site needs about a second to
//! answer, and starting a new search cancels the one before, so firing one per keystroke would
//! show nothing until typing stops. Instead, newer text waits (`pending`) until the running search
//! has shown results, then goes out at once. The last results stay up meanwhile, so each service's
//! list keeps catching up with the typing at its own pace.

use crate::svc::{PerSvc, Svc};
use serde_json::{Value, json};

/// Longest query we pass on, in characters.
pub const MAX_QUERY: usize = 200;
/// Most results kept per service.
pub const MAX_HITS: usize = 20;
/// A service that has not answered by then is shown as failed.
pub const TIMEOUT_MS: u64 = 15_000;
/// Newer text waiting on a search with no results this long goes out anyway.
pub const STUCK_MS: u64 = 2_500;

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
    /// The service marks it explicit (its "E" badge).
    pub explicit: bool,
    /// A song's own link (`watch?v=..`, `/track/..`), for the queue; checked by `protocol`.
    pub link: Option<String>,
    /// The service plays it for paying accounts only (SoundCloud Go+); it has no link then.
    pub paid: bool,
    pub idx: u32,
}

/// Where a service's current search stands.
#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Idle,
    /// Sent; no results for it yet (the previous results, if any, are still shown).
    Searching,
    /// Results so far; the page is still filling in its list.
    Partial,
    Done,
    Failed(String),
}

/// A search to send to one service's page.
#[derive(Clone, Debug, PartialEq)]
pub struct Dispatch {
    pub svc: Svc,
    pub id: u32,
    pub query: String,
}

#[derive(Clone, Debug)]
struct SideState {
    id: u32,
    query: String,
    started_ms: u64,
    status: Status,
    /// The results on screen and the search they came from (may be an earlier one).
    hits: Vec<Hit>,
    hits_id: u32,
    hits_query: String,
    took_ms: Option<u64>,
    done_ms: Option<u64>,
    pending: Option<String>,
}

impl Default for SideState {
    fn default() -> Self {
        SideState {
            id: 0,
            query: String::new(),
            started_ms: 0,
            status: Status::Idle,
            hits: Vec::new(),
            hits_id: 0,
            hits_query: String::new(),
            took_ms: None,
            done_ms: None,
            pending: None,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Search {
    pub open: bool,
    query: String,
    next_id: u32,
    sides: PerSvc<SideState>,
    off: PerSvc<bool>,
}

impl Search {
    /// A service switched off is not searched, and what it had found is dropped.
    pub fn set_on(&mut self, svc: Svc, on: bool) {
        self.off[svc.idx()] = !on;
        self.sides[svc.idx()] = SideState::default();
    }

    /// The latest text the frame sent.
    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn status(&self, svc: Svc) -> &Status {
        &self.sides[svc.idx()].status
    }

    /// The results shown for this service, and the search id they belong to.
    pub fn hits(&self, svc: Svc) -> &[Hit] {
        &self.sides[svc.idx()].hits
    }

    pub fn hits_id(&self, svc: Svc) -> u32 {
        self.sides[svc.idx()].hits_id
    }

    /// The query the shown results are for.
    pub fn hits_query(&self, svc: Svc) -> &str {
        &self.sides[svc.idx()].hits_query
    }

    /// Time from sending the service's current search to its first results.
    pub fn took_ms(&self, svc: Svc) -> Option<u64> {
        self.sides[svc.idx()].took_ms
    }

    /// Time to its settled list.
    pub fn done_ms(&self, svc: Svc) -> Option<u64> {
        self.sides[svc.idx()].done_ms
    }

    fn dispatch(&mut self, svc: Svc, query: String, now_ms: u64) -> Dispatch {
        self.next_id = self.next_id.wrapping_add(1).max(1);
        let s = &mut self.sides[svc.idx()];
        s.id = self.next_id;
        s.query = query.clone();
        s.started_ms = now_ms;
        s.status = Status::Searching;
        s.took_ms = None;
        s.done_ms = None;
        s.pending = None;
        Dispatch { svc, id: s.id, query }
    }

    /// New text to search for. Returns the searches to send now; a service still waiting on its
    /// first results keeps the text as pending and gets it once they arrive. With `now` (typing
    /// paused, or Enter) the text goes out at once, replacing an older search still running; a
    /// service already on this exact text is left alone.
    pub fn start(&mut self, query: String, now: bool, now_ms: u64) -> Vec<Dispatch> {
        self.query = query.clone();
        let mut out = Vec::new();
        for svc in Svc::ALL {
            if self.off[svc.idx()] {
                continue;
            }
            let s = &mut self.sides[svc.idx()];
            if now && s.query == query && !matches!(s.status, Status::Idle | Status::Failed(_)) {
                s.pending = None;
                continue;
            }
            if !now && s.status == Status::Searching && now_ms.saturating_sub(s.started_ms) < STUCK_MS {
                s.pending = Some(query.clone());
            } else {
                out.push(self.dispatch(svc, query.clone(), now_ms));
            }
        }
        out
    }

    /// A new document in this service: a search it was still answering went with the old one, or
    /// was sent before the page could take it. The same search again, if there is one.
    pub fn again(&mut self, svc: Svc, now_ms: u64) -> Option<Dispatch> {
        if !self.searching(svc) {
            return None;
        }
        let s = &mut self.sides[svc.idx()];
        s.started_ms = now_ms;
        Some(Dispatch { svc, id: s.id, query: s.query.clone() })
    }

    /// Waiting on this service (it may have sent some results already); the host keeps polling it.
    pub fn searching(&self, svc: Svc) -> bool {
        matches!(self.sides[svc.idx()].status, Status::Searching | Status::Partial)
    }

    pub fn any_searching(&self) -> bool {
        Svc::ALL.into_iter().any(|s| self.searching(s))
    }

    /// A service's answer: `done` false for results so far, true for the settled list. A page may
    /// still fill its list in after it settled (Spotify adds a second batch up to a second later),
    /// so later lists for the same search replace the shown one. Returns whether it was taken;
    /// then [`Search::take_pending`] gives newer text waiting for this service, if any.
    pub fn answer(&mut self, svc: Svc, id: u32, outcome: Result<Vec<Hit>, String>, done: bool, now_ms: u64) -> bool {
        let s = &mut self.sides[svc.idx()];
        if id != s.id || matches!(s.status, Status::Idle | Status::Failed(_)) {
            return false;
        }
        // Once settled, it stays settled; an error after results changes nothing.
        let settled = s.status == Status::Done;
        let done = done || settled;
        let elapsed = now_ms.saturating_sub(s.started_ms);
        match outcome {
            Ok(mut hits) => {
                // An empty list is only an answer once it has settled ("no results").
                if !done && hits.is_empty() {
                    return false;
                }
                hits.truncate(MAX_HITS);
                s.hits = hits;
                s.hits_id = id;
                s.hits_query = s.query.clone();
                s.status = if done { Status::Done } else { Status::Partial };
            }
            Err(_) if settled => return false,
            Err(e) => s.status = Status::Failed(e),
        }
        s.took_ms.get_or_insert(elapsed);
        if s.status != Status::Partial {
            s.done_ms.get_or_insert(elapsed);
        }
        true
    }

    /// Newer text waiting for this service, sent once its current search has shown something.
    pub fn take_pending(&mut self, svc: Svc, now_ms: u64) -> Option<Dispatch> {
        let s = &mut self.sides[svc.idx()];
        if s.status == Status::Searching {
            return None;
        }
        let q = s.pending.take()?;
        Some(self.dispatch(svc, q, now_ms))
    }

    /// Times out slow services and frees stuck ones for newer text. Returns whether anything
    /// changed and the searches to send.
    pub fn check_timeouts(&mut self, now_ms: u64) -> (bool, Vec<Dispatch>) {
        let mut changed = false;
        let mut out = Vec::new();
        for svc in Svc::ALL {
            let s = &mut self.sides[svc.idx()];
            let age = now_ms.saturating_sub(s.started_ms);
            if s.status == Status::Searching && s.pending.is_some() && age >= STUCK_MS {
                let q = s.pending.take().unwrap_or_default();
                out.push(self.dispatch(svc, q, now_ms));
                changed = true;
                continue;
            }
            if age < TIMEOUT_MS {
                continue;
            }
            match s.status {
                Status::Searching => s.status = Status::Failed("No answer from the page".into()),
                // What it found so far is what it found.
                Status::Partial => s.status = Status::Done,
                _ => continue,
            }
            changed = true;
        }
        (changed, out)
    }

    /// The result the frame asked to open, if it is one of the results shown.
    pub fn hit(&self, svc: Svc, id: u32, idx: u32) -> Option<&Hit> {
        let s = &self.sides[svc.idx()];
        if id == 0 || id != s.hits_id {
            return None;
        }
        s.hits.iter().find(|h| h.idx == idx)
    }

    pub fn to_json(&self) -> Value {
        let side = |svc: Svc| {
            let s = &self.sides[svc.idx()];
            let items: Vec<Value> = s
                .hits
                .iter()
                .map(|h| json!({ "kind": h.kind.key(), "label": h.kind.label(), "title": h.title, "subtitle": h.subtitle, "art": h.art, "explicit": h.explicit, "canQueue": h.link.is_some(), "paid": h.paid, "idx": h.idx }))
                .collect();
            let (status, error) = match &s.status {
                Status::Idle => ("idle", None),
                Status::Searching => ("searching", None),
                Status::Partial => ("partial", None),
                Status::Done if s.hits.is_empty() => ("empty", None),
                Status::Done => ("done", None),
                Status::Failed(e) => ("failed", Some(e.clone())),
            };
            json!({
                "status": status, "busy": s.status == Status::Searching || s.pending.is_some(),
                "id": s.hits_id, "query": s.hits_query, "items": items, "error": error, "ms": s.took_ms,
            })
        };
        let mut v = json!({ "open": self.open, "query": self.query });
        for svc in Svc::ALL {
            v[svc.key()] = side(svc);
        }
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(i: u32) -> Hit {
        Hit { kind: Kind::Song, title: format!("Song {i}"), subtitle: String::new(), art: None, explicit: false, link: None, paid: false, idx: i }
    }

    /// SoundCloud switched off: it must take no part in any of these.
    fn two() -> Search {
        let mut s = Search::default();
        s.set_on(Svc::SoundCloud, false);
        s
    }

    fn id_for(d: &[Dispatch], svc: Svc) -> u32 {
        d.iter().find(|x| x.svc == svc).map(|x| x.id).expect("dispatched")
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
    fn typing_waits_for_the_running_search_then_sends_the_latest_text() {
        let mut s = two();
        let d = s.start("ke".into(), false, 1_000);
        assert_eq!(d.len(), 2, "both services start at once");
        let (y1, s1) = (id_for(&d, Svc::Ytm), id_for(&d, Svc::Spotify));
        // More typing while both are still on their first search: nothing new goes out yet.
        assert!(s.start("kend".into(), false, 1_200).is_empty());
        assert!(s.start("kendrick".into(), false, 1_400).is_empty());
        assert_eq!(s.query(), "kendrick");
        // Spotify answers first: its results show, and the latest text goes out to it right away.
        assert!(s.answer(Svc::Spotify, s1, Ok(vec![hit(1)]), false, 1_600));
        assert_eq!(s.took_ms(Svc::Spotify), Some(600));
        assert!(s.take_pending(Svc::Ytm, 1_600).is_none(), "YouTube Music still has nothing to show");
        let next = s.take_pending(Svc::Spotify, 1_600).expect("pending text sent");
        assert!(s.take_pending(Svc::Spotify, 1_600).is_none(), "sent once");
        assert_eq!((next.svc, next.query.as_str()), (Svc::Spotify, "kendrick"));
        assert_eq!((s.hits(Svc::Spotify).len(), s.hits_query(Svc::Spotify), s.hits_id(Svc::Spotify)), (1, "ke", s1));
        assert_eq!(s.status(Svc::Spotify), &Status::Searching, "searching again, old results still shown");
        assert_eq!(s.hit(Svc::Spotify, s1, 1).map(|h| h.title.as_str()), Some("Song 1"), "shown results stay openable");
        // A late list for the replaced search is ignored.
        assert!(!s.answer(Svc::Spotify, s1, Ok(vec![hit(9)]), true, 1_700));
        // YouTube Music is slower; it still gets only the latest text, once.
        assert!(s.answer(Svc::Ytm, y1, Ok(vec![hit(2)]), true, 2_200));
        assert_eq!(s.take_pending(Svc::Ytm, 2_200).map(|d| d.query), Some("kendrick".into()));
        assert_eq!(s.done_ms(Svc::Ytm), None, "times are for the new search");
        assert!(s.any_searching());
    }

    #[test]
    fn a_pause_in_typing_sends_the_text_at_once() {
        let mut s = two();
        let d = s.start("ke".into(), false, 0);
        assert!(s.start("kendrick".into(), false, 200).is_empty(), "waits on the running search");
        // Typing paused on "kendrick": it goes out now, replacing the "ke" searches.
        let now = s.start("kendrick".into(), true, 500);
        assert_eq!(now.len(), 2);
        assert!(now.iter().all(|x| x.query == "kendrick" && x.id != id_for(&d, x.svc)));
        assert!(s.take_pending(Svc::Ytm, 600).is_none(), "nothing left pending");
        // Enter on the same text while it runs (or after) does not start it over.
        assert!(s.start("kendrick".into(), true, 700).is_empty());
        let y = id_for(&now, Svc::Ytm);
        assert!(s.answer(Svc::Ytm, y, Ok(vec![hit(1)]), true, 1_500));
        assert!(s.start("kendrick".into(), true, 1_600).is_empty());
        // A late answer for a replaced search is ignored.
        assert!(!s.answer(Svc::Spotify, id_for(&d, Svc::Spotify), Ok(vec![hit(2)]), true, 900));
    }

    #[test]
    fn answers_and_settling() {
        let mut s = two();
        let d = s.start("x".into(), false, 1_000);
        let id = id_for(&d, Svc::Ytm);
        assert!(!s.answer(Svc::Ytm, id, Ok(vec![]), false, 1_100), "an unsettled empty list is not an answer");
        assert_eq!(s.status(Svc::Ytm), &Status::Searching);
        assert!(s.answer(Svc::Ytm, id, Ok(vec![hit(0)]), false, 1_300));
        assert!(s.answer(Svc::Ytm, id, Ok(vec![hit(0), hit(1)]), false, 1_500));
        assert!(s.searching(Svc::Ytm), "still filling in");
        assert_eq!(s.to_json()["ytm"]["status"], "partial");
        assert!(s.answer(Svc::Ytm, id, Ok(vec![hit(0), hit(1), hit(2)]), true, 1_900));
        assert_eq!((s.took_ms(Svc::Ytm), s.done_ms(Svc::Ytm)), (Some(300), Some(900)));
        assert!(!s.searching(Svc::Ytm));
        // The page filled in more after settling: the list grows, still settled, times unchanged.
        assert!(s.answer(Svc::Ytm, id, Ok(vec![hit(0), hit(1), hit(2), hit(3)]), false, 2_600));
        assert_eq!((s.status(Svc::Ytm), s.hits(Svc::Ytm).len()), (&Status::Done, 4));
        assert_eq!((s.took_ms(Svc::Ytm), s.done_ms(Svc::Ytm)), (Some(300), Some(900)));
        assert!(!s.answer(Svc::Ytm, id, Err("late".into()), true, 2_700), "an error after the list settled is dropped");
        let sp = id_for(&d, Svc::Spotify);
        assert!(s.answer(Svc::Spotify, sp, Err("Search box not found".into()), true, 3_100));
        assert!(!s.any_searching());
        assert!(!s.answer(Svc::Spotify, sp, Ok(vec![hit(1)]), true, 3_200), "nothing after a failure");
    }

    #[test]
    fn results_are_capped() {
        let mut s = two();
        let d = s.start("x".into(), false, 0);
        s.answer(Svc::Spotify, id_for(&d, Svc::Spotify), Ok((0..50).map(hit).collect()), true, 10);
        assert_eq!(s.hits(Svc::Spotify).len(), MAX_HITS);
    }

    #[test]
    fn slow_services_time_out_and_stuck_ones_take_newer_text() {
        let mut s = two();
        let d = s.start("x".into(), false, 1_000);
        s.answer(Svc::Ytm, id_for(&d, Svc::Ytm), Ok(vec![hit(0)]), false, 2_000);
        assert_eq!(s.check_timeouts(1_000 + TIMEOUT_MS - 1), (false, vec![]));
        let (changed, sent) = s.check_timeouts(1_000 + TIMEOUT_MS);
        assert!(changed && sent.is_empty());
        assert!(matches!(s.status(Svc::Spotify), Status::Failed(_)));
        assert_eq!(s.status(Svc::Ytm), &Status::Done, "partial results become the answer");
        // A service stuck without results does not hold newer text back for long.
        let mut s = two();
        let d = s.start("a".into(), false, 0);
        assert!(s.start("ab".into(), false, 100).is_empty());
        assert_eq!(s.check_timeouts(STUCK_MS - 1), (false, vec![]));
        let (changed, sent) = s.check_timeouts(STUCK_MS);
        assert!(changed);
        assert_eq!(sent.iter().map(|x| x.query.as_str()).collect::<Vec<_>>(), ["ab", "ab"]);
        assert!(sent.iter().all(|x| x.id != id_for(&d, x.svc)));
        // And once stuck that long, new text goes straight out.
        let mut s = two();
        s.start("a".into(), false, 0);
        assert_eq!(s.start("ab".into(), false, STUCK_MS).len(), 2);
    }

    #[test]
    fn opening_a_hit_needs_the_shown_results_and_a_real_idx() {
        let mut s = two();
        let d = s.start("x".into(), false, 0);
        let id = id_for(&d, Svc::Ytm);
        s.answer(Svc::Ytm, id, Ok(vec![hit(3), hit(7)]), true, 5);
        assert_eq!(s.hit(Svc::Ytm, id, 7).map(|h| h.title.as_str()), Some("Song 7"));
        assert!(s.hit(Svc::Ytm, id, 4).is_none());
        assert!(s.hit(Svc::Ytm, id + 100, 7).is_none());
        assert!(s.hit(Svc::Spotify, id_for(&d, Svc::Spotify), 7).is_none(), "nothing shown there yet");
        assert!(s.hit(Svc::Spotify, 0, 7).is_none());
    }

    #[test]
    fn json_for_the_frame() {
        let mut s = Search { open: true, ..Default::default() };
        let d = s.start("hope".into(), false, 0);
        s.answer(Svc::Ytm, id_for(&d, Svc::Ytm), Ok(vec![]), true, 400);
        let j = s.to_json();
        assert_eq!(j["open"], true);
        assert_eq!(j["query"], "hope");
        assert_eq!(j["ytm"]["status"], "empty");
        assert_eq!(j["ytm"]["ms"], 400);
        assert_eq!(j["ytm"]["busy"], false);
        assert_eq!(j["spotify"]["status"], "searching");
        assert_eq!(j["spotify"]["busy"], true);
        let sp = id_for(&d, Svc::Spotify);
        s.answer(Svc::Spotify, sp, Ok(vec![hit(2)]), true, 900);
        let j = s.to_json();
        assert_eq!(j["spotify"]["id"], sp);
        assert_eq!(j["spotify"]["query"], "hope");
        assert_eq!(j["spotify"]["items"][0]["title"], "Song 2");
        assert_eq!(j["spotify"]["items"][0]["kind"], "song");
        assert_eq!(j["spotify"]["items"][0]["label"], "Song");
        assert_eq!(j["spotify"]["items"][0]["idx"], 2);
        assert_eq!(j["spotify"]["items"][0]["explicit"], false);
    }
}
