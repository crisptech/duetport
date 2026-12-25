//! Liking songs from the dock.
//!
//! The heart of the service that plays the song presses that site's own like button. The heart
//! of another service looks the song up there (the site's own search, in place) and lists its
//! top song matches; the user picks any of them, one after another, and that site's own like button
//! for each is pressed. The list stays open until the user closes it.
//! Nothing is liked without the user's click, and a like is never undone from here (Spotify's
//! button on a liked song opens its "Add to playlist" dialog instead of unliking).

use crate::search;
use crate::svc::Svc;
use serde_json::{Value, json};

/// Most matches listed for the user to pick from.
pub const MAX_MATCHES: usize = 5;
/// A service that has not answered by then is shown as failed.
pub const TIMEOUT_MS: u64 = 15_000;
/// A pressed like button that the page has not confirmed by then counts as not taken.
pub const SAVE_TIMEOUT_MS: u64 = 8_000;
/// How many cross-service likes are remembered (so the heart stays filled for that song).
const MAX_SAVED: usize = 200;

/// One song that service lists for the playing song. `idx` is the page's own handle.
#[derive(Clone, Debug, PartialEq)]
pub struct Match {
    pub title: String,
    pub subtitle: String,
    pub art: Option<String>,
    pub explicit: bool,
    /// Already in the user's liked songs there.
    pub liked: bool,
    pub idx: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Searching,
    /// Matches so far; the page is still filling in its list.
    Partial,
    Ready,
    Failed(String),
    /// The site's like button for this match was pressed; waiting to see it take.
    Saving(u32),
    Saved(u32),
    SaveFailed(u32),
}

/// The open "like it on another service" list.
#[derive(Clone, Debug, PartialEq)]
pub struct Finder {
    /// The service to like the song in.
    pub svc: Svc,
    /// The service it plays or is listed in.
    pub from: Svc,
    pub id: u32,
    pub query: String,
    /// The song it is for (`track_key`), and how it is shown.
    pub key: String,
    pub title: String,
    pub artist: String,
    pub status: Status,
    pub matches: Vec<Match>,
    /// Picked while another like was still being saved: pressed next, in this order.
    pub waiting: Vec<u32>,
    /// The site did not take these; each can be tried again.
    pub failed: Vec<u32>,
    /// The page's list is complete (or as complete as it gets).
    settled: bool,
    started_ms: u64,
    saving_ms: u64,
}

#[derive(Clone, Debug, Default)]
pub struct Likes {
    next_id: u32,
    pub finder: Option<Finder>,
    /// Songs liked in another service from here: (service, track key).
    saved: Vec<(Svc, String)>,
}

/// Identifies a song across services: its title and artist as the playing page names them.
pub fn track_key(title: &str, artist: &str) -> String {
    format!("{}\u{1f}{}", title.trim().to_lowercase(), artist.trim().to_lowercase())
}

/// Bracketed parts that only describe the upload, not the song.
fn is_noise(part: &str) -> bool {
    let p = part.to_lowercase();
    let words = ["official", "video", "audio", "lyric", "visuali", "hd", "hq", "4k", "mv", "explicit", "clean", "premiere"];
    if ["free download", "free dl", "out now"].iter().any(|n| p.contains(n)) {
        return true;
    }
    p.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).any(|w| words.iter().any(|n| w.starts_with(n)))
}

/// Drops "(Official Video)", "[Lyrics]", "(feat. X)", a trailing "HD" and the like.
fn clean_title(title: &str) -> String {
    let mut out = String::new();
    let mut rest = title;
    while let Some(i) = rest.find(['(', '[']) {
        let close = if rest[i..].starts_with('(') { ')' } else { ']' };
        let Some(j) = rest[i..].find(close).map(|j| i + j) else { break };
        let inner = &rest[i + 1..j];
        let feat = inner.trim_start().to_lowercase();
        let featured = feat.starts_with("feat") || feat.starts_with("ft.") || feat.starts_with("ft ") || feat.starts_with("with ");
        out.push_str(&rest[..i]);
        if !is_noise(inner) && !featured {
            out.push_str(&rest[i..=j]);
        }
        rest = &rest[j + 1..];
    }
    out.push_str(rest);
    // "Song ft. Someone" / "Song feat. Someone" outside brackets.
    let lower = out.to_lowercase();
    for sep in [" ft. ", " feat. ", " ft ", " feat "] {
        if let Some(i) = lower.find(sep) {
            out.truncate(i);
            break;
        }
    }
    let mut words: Vec<&str> = out.split_whitespace().collect();
    while words.last().is_some_and(|w| matches!(w.to_lowercase().as_str(), "hd" | "hq" | "4k" | "-" | "|")) {
        words.pop();
    }
    words.join(" ")
}

/// An uploader name as the artist: "JenniferLopezVEVO" -> "JenniferLopez", "Band - Topic" -> "Band".
fn clean_artist(artist: &str) -> String {
    let first = artist.split([',', '&']).next().unwrap_or("").trim();
    let first = first.strip_suffix(" - Topic").unwrap_or(first);
    let first = first.strip_suffix("VEVO").unwrap_or(first);
    first.trim().to_string()
}

/// What to search another service for: the song's title without upload noise, and its first
/// artist. A video title written "Artist - Song" loses the artist part (it is added once).
/// On SoundCloud (`from`) the artist is whoever uploaded the song, often a label or a channel: a
/// title that names an artist itself is searched as it is.
pub fn like_query(from: Svc, title: &str, artist: &str) -> Option<String> {
    // SoundCloud names are user names: "Chris_Brown" is searched as "Chris Brown".
    let spaced;
    let artist = if from == Svc::SoundCloud {
        spaced = artist.replace('_', " ");
        spaced.as_str()
    } else {
        artist
    };
    let artist = clean_artist(artist);
    let mut title = clean_title(title);
    if from == Svc::SoundCloud && title.contains(" - ") {
        return search::clean_query(&title);
    }
    if let Some((left, right)) = title.split_once(" - ") {
        let l = left.trim().to_lowercase();
        let a = artist.to_lowercase().replace(' ', "");
        if !right.trim().is_empty() && (l.replace(' ', "") == a || l.contains(&artist.to_lowercase()) || artist.is_empty()) {
            title = clean_title(right);
        }
    }
    let q = if artist.is_empty() || title.to_lowercase().contains(&artist.to_lowercase()) { title } else { format!("{title} {artist}") };
    search::clean_query(&q)
}

impl Likes {
    /// Opens the list for the song `title`/`artist`, to be liked in `svc`. Returns the search
    /// to send to that service's page: (id, query). `query` replaces the one made from the song
    /// (the user edited it).
    pub fn start(&mut self, svc: Svc, from: Svc, title: &str, artist: &str, query: Option<String>, now_ms: u64) -> Option<(u32, String)> {
        let query = query.or_else(|| like_query(from, title, artist))?;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        self.finder = Some(Finder {
            svc,
            from,
            id: self.next_id,
            query: query.clone(),
            key: track_key(title, artist),
            title: title.to_string(),
            artist: artist.to_string(),
            status: Status::Searching,
            matches: Vec::new(),
            waiting: Vec::new(),
            failed: Vec::new(),
            settled: false,
            started_ms: now_ms,
            saving_ms: 0,
        });
        Some((self.next_id, query))
    }

    /// The open list is still searching (the host keeps polling its page).
    pub fn searching(&self) -> Option<Svc> {
        self.finder.as_ref().filter(|f| !f.settled && !matches!(f.status, Status::Failed(_))).map(|f| f.svc)
    }

    /// A like button was pressed and the page has not said yet whether it took (the host asks).
    pub fn saving(&self) -> Option<Svc> {
        self.finder.as_ref().filter(|f| matches!(f.status, Status::Saving(_))).map(|f| f.svc)
    }

    /// The page's matches for search `id`. Returns whether they were taken.
    pub fn answer(&mut self, svc: Svc, id: u32, outcome: Result<Vec<Match>, String>, done: bool) -> bool {
        let Some(f) = self.finder.as_mut().filter(|f| f.svc == svc && f.id == id) else { return false };
        if matches!(f.status, Status::Saving(_) | Status::Saved(_) | Status::SaveFailed(_)) {
            // Songs were picked already: later rows are added, the ones on show stay where they are.
            f.settled |= done;
            let Ok(mut m) = outcome else { return false };
            m.truncate(MAX_MATCHES);
            let same = |a: &Match, b: &Match| (a.idx, &a.title, &a.subtitle) == (b.idx, &b.title, &b.subtitle);
            if m.len() <= f.matches.len() || !f.matches.iter().zip(&m).all(|(a, b)| same(a, b)) {
                return false;
            }
            m.iter_mut().zip(&f.matches).for_each(|(new, old)| new.liked |= old.liked);
            f.matches = m;
            return true;
        }
        if matches!(f.status, Status::Failed(_)) {
            return false;
        }
        f.settled = done;
        match outcome {
            Ok(mut m) => {
                if !done && m.is_empty() {
                    return false;
                }
                m.truncate(MAX_MATCHES);
                f.matches = m;
                f.status = if done { Status::Ready } else { Status::Partial };
            }
            Err(_) if f.status == Status::Ready => return false,
            Err(e) => f.status = Status::Failed(e),
        }
        true
    }

    /// The user picked match `idx` of list `id`: returns the service and the match to press the
    /// like button of. Not when it is liked already (it simply counts as saved), nor while another
    /// like is being saved (it waits its turn, see `next_waiting`).
    pub fn pick(&mut self, id: u32, idx: u32, now_ms: u64) -> Option<(Svc, Match)> {
        let f = self.finder.as_mut().filter(|f| f.id == id && !matches!(f.status, Status::Searching | Status::Failed(_)))?;
        let m = f.matches.iter().find(|m| m.idx == idx)?.clone();
        if let Status::Saving(now) = f.status {
            if now != idx && !m.liked && !f.waiting.contains(&idx) {
                f.waiting.push(idx);
            }
            return None;
        }
        f.failed.retain(|i| *i != idx);
        if m.liked {
            f.status = Status::Saved(idx);
            let (svc, key) = (f.svc, f.key.clone());
            self.remember(svc, key);
            return None;
        }
        f.status = Status::Saving(idx);
        f.saving_ms = now_ms;
        Some((f.svc, m))
    }

    /// The next song picked while another like was being saved, once that one is done.
    pub fn next_waiting(&mut self, now_ms: u64) -> Option<(Svc, u32, Match)> {
        let f = self.finder.as_mut().filter(|f| !f.waiting.is_empty() && !matches!(f.status, Status::Saving(_)))?;
        let (id, idx) = (f.id, f.waiting.remove(0));
        self.pick(id, idx, now_ms).map(|(svc, m)| (svc, id, m))
    }

    /// The page says whether the like for match `idx` took.
    pub fn saved(&mut self, svc: Svc, id: u32, idx: u32, ok: bool) -> bool {
        let Some(f) = self.finder.as_mut().filter(|f| f.svc == svc && f.id == id && f.status == Status::Saving(idx)) else { return false };
        if ok {
            f.status = Status::Saved(idx);
            if let Some(m) = f.matches.iter_mut().find(|m| m.idx == idx) {
                m.liked = true;
            }
            let (svc, key) = (f.svc, f.key.clone());
            self.remember(svc, key);
        } else {
            f.failed.push(idx);
            f.status = Status::SaveFailed(idx);
        }
        true
    }

    fn remember(&mut self, svc: Svc, key: String) {
        if !self.saved_for(svc, &key) {
            self.saved.push((svc, key));
            if self.saved.len() > MAX_SAVED {
                self.saved.remove(0);
            }
        }
    }

    /// This song was liked in `svc` from here.
    pub fn saved_for(&self, svc: Svc, key: &str) -> bool {
        self.saved.iter().any(|(s, k)| *s == svc && k == key)
    }

    pub fn close(&mut self) -> bool {
        self.finder.take().is_some()
    }

    /// Fails a search that has had no answer for TIMEOUT_MS, and settles one that has some; a
    /// like the page never confirmed (it reloaded meanwhile) counts as not taken.
    pub fn check_timeout(&mut self, now_ms: u64) -> bool {
        let Some(f) = self.finder.as_mut() else { return false };
        if let Status::Saving(i) = f.status {
            if now_ms.saturating_sub(f.saving_ms) < SAVE_TIMEOUT_MS {
                return false;
            }
            f.failed.push(i);
            f.status = Status::SaveFailed(i);
            return true;
        }
        if now_ms.saturating_sub(f.started_ms) < TIMEOUT_MS {
            return false;
        }
        f.settled = true;
        match f.status {
            Status::Searching => f.status = Status::Failed("No answer from the page".into()),
            Status::Partial => f.status = Status::Ready,
            _ => return false,
        }
        true
    }

    /// For the frame: the open list (or null) and, for the song now playing (`key`), the
    /// services it was liked in from here.
    pub fn to_json(&self, key: Option<&str>) -> Value {
        let finder = self.finder.as_ref().map(|f| {
            let (status, idx) = match &f.status {
                Status::Searching => ("searching", None),
                Status::Partial => ("partial", None),
                Status::Ready => ("ready", None),
                Status::Failed(_) => ("failed", None),
                Status::Saving(i) => ("saving", Some(*i)),
                Status::Saved(i) => ("saved", Some(*i)),
                Status::SaveFailed(i) => ("saveFailed", Some(*i)),
            };
            json!({
                "svc": f.svc.key(),
                "from": f.from.key(),
                "id": f.id,
                "query": f.query,
                "title": f.title,
                "artist": f.artist,
                "status": status,
                "error": match &f.status { Status::Failed(e) => Some(e.as_str()), _ => None },
                "idx": idx,
                "waiting": f.waiting,
                "failed": f.failed,
                "matches": f.matches.iter().map(|m| json!({
                    "title": m.title, "subtitle": m.subtitle, "art": m.art, "explicit": m.explicit, "liked": m.liked, "idx": m.idx,
                })).collect::<Vec<_>>(),
            })
        });
        let saved = |svc: Svc| key.is_some_and(|k| self.saved_for(svc, k));
        let saved: serde_json::Map<String, Value> = Svc::ALL.into_iter().map(|s| (s.key().into(), json!(saved(s)))).collect();
        json!({ "finder": finder, "saved": saved })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(idx: u32, liked: bool) -> Match {
        Match { title: format!("Song {idx}"), subtitle: "Band".into(), art: None, explicit: false, liked, idx }
    }

    #[test]
    fn queries_drop_upload_noise() {
        assert_eq!(like_query(Svc::Ytm, "On The Floor ft. Pitbull", "Jennifer Lopez").as_deref(), Some("On The Floor Jennifer Lopez"));
        assert_eq!(like_query(Svc::Ytm, "Jennifer Lopez - On The Floor (Official Video) HD", "JenniferLopezVEVO").as_deref(), Some("On The Floor JenniferLopez"));
        assert_eq!(like_query(Svc::Ytm, "NUMB (feat. Someone) [Official Audio]", "XXXTENTACION").as_deref(), Some("NUMB XXXTENTACION"));
        assert_eq!(like_query(Svc::Ytm, "Song (Extended Mix)", "Band - Topic").as_deref(), Some("Song (Extended Mix) Band"), "versions are kept");
        assert_eq!(like_query(Svc::Ytm, "removeface, Lumi Athena - ON THE FLOOR (Lyrics)", "removeface").as_deref(), Some("ON THE FLOOR removeface"));
        assert_eq!(like_query(Svc::Ytm, "Fixture One", "Test tones (ytm)").as_deref(), Some("Fixture One Test tones (ytm)"));
        assert_eq!(like_query(Svc::Ytm, "Song", "A, B & C").as_deref(), Some("Song A"), "first artist only");
        assert_eq!(like_query(Svc::SoundCloud, "Some Band - Song [FREE DOWNLOAD]", "A Label").as_deref(), Some("Some Band - Song"), "not the uploader");
        assert_eq!(like_query(Svc::SoundCloud, "Song (Premiere)", "Some Band").as_deref(), Some("Song Some Band"));
        // Seen 2026-12-20: "Call Me Every Day (feat. Wizkid)" uploaded by "Chris_Brown".
        assert_eq!(like_query(Svc::SoundCloud, "Call Me Every Day (feat. Wizkid)", "Chris_Brown").as_deref(), Some("Call Me Every Day Chris Brown"));
        assert_eq!(like_query(Svc::Spotify, "Song", "snake_case").as_deref(), Some("Song snake_case"), "only SoundCloud names are user names");
        assert_eq!(like_query(Svc::Spotify, "Song - 2011 Remaster", "Band").as_deref(), Some("Song - 2011 Remaster Band"));
        assert_eq!(like_query(Svc::Ytm, "", ""), None);
        assert_eq!(like_query(Svc::Ytm, "(Official Video)", ""), None);
    }

    #[test]
    fn a_pick_is_pressed_once_and_remembered_when_it_takes() {
        let mut l = Likes::default();
        let (id, q) = l.start(Svc::Spotify, Svc::Ytm, "Song", "Band", None, 0).unwrap();
        assert_eq!(q, "Song Band");
        assert_eq!(l.searching(), Some(Svc::Spotify));
        assert!(!l.answer(Svc::Ytm, id, Ok(vec![m(0, false)]), true), "wrong service");
        assert!(!l.answer(Svc::Spotify, id + 1, Ok(vec![m(0, false)]), true), "old search");
        assert!(!l.answer(Svc::Spotify, id, Ok(vec![]), false), "an empty list counts only once settled");
        let many = (0..8).map(|i| m(i, false)).collect();
        assert!(l.answer(Svc::Spotify, id, Ok(many), true));
        assert_eq!(l.finder.as_ref().unwrap().matches.len(), MAX_MATCHES);
        assert_eq!(l.searching(), None);

        let (svc, hit) = l.pick(id, 2, 0).unwrap();
        assert_eq!((svc, hit.idx), (Svc::Spotify, 2));
        assert!(l.pick(id, 3, 0).is_none(), "one save at a time");
        assert_eq!(l.saving(), Some(Svc::Spotify));
        assert!(!l.saved(Svc::Spotify, id, 1, true), "not the pressed one");
        assert!(l.saved(Svc::Spotify, id, 2, true));
        assert_eq!(l.finder.as_ref().unwrap().status, Status::Saved(2));
        assert!(l.saved_for(Svc::Spotify, &track_key("Song", "Band")));
        assert!(!l.saved_for(Svc::Ytm, &track_key("Song", "Band")));
        let j = l.to_json(Some(&track_key(" song ", "BAND")));
        assert_eq!(j["saved"]["spotify"], true);
        assert_eq!(j["finder"]["status"], "saved");
        assert_eq!(j["finder"]["matches"][2]["liked"], true);
    }

    #[test]
    fn every_match_can_be_liked_from_one_list() {
        let mut l = Likes::default();
        let (id, _) = l.start(Svc::Spotify, Svc::Ytm, "Song", "Band", None, 0).unwrap();
        l.answer(Svc::Spotify, id, Ok((0..5).map(|i| m(i, false)).collect()), true);
        // Five quick clicks: one is pressed, the others wait their turn.
        assert_eq!(l.pick(id, 0, 0).unwrap().1.idx, 0);
        for i in [2, 1, 1, 0, 4, 3] {
            assert!(l.pick(id, i, 0).is_none(), "one press at a time");
        }
        assert_eq!(l.finder.as_ref().unwrap().waiting, [2, 1, 4, 3], "each once, in the order clicked");
        assert!(l.next_waiting(0).is_none(), "not while one is being saved");
        for (done, next) in [(0, 2), (2, 1), (1, 4), (4, 3)] {
            assert!(l.saved(Svc::Spotify, id, done, done != 1), "match 1 does not take");
            let (svc, list, hit) = l.next_waiting(5).unwrap();
            assert_eq!((svc, list, hit.idx), (Svc::Spotify, id, next));
        }
        assert!(l.saved(Svc::Spotify, id, 3, true));
        assert!(l.next_waiting(5).is_none());
        let f = l.finder.as_ref().expect("the list stays open");
        assert_eq!(f.matches.iter().map(|m| m.liked).collect::<Vec<_>>(), [true, false, true, true, true]);
        assert_eq!(l.to_json(None)["finder"]["failed"], json!([1]));
        assert!(l.pick(id, 1, 9).is_some(), "the one that failed can be tried again");
        assert!(l.finder.as_ref().unwrap().failed.is_empty());
    }

    #[test]
    fn rows_that_come_after_a_pick_are_added_and_the_old_ones_stay() {
        let mut l = Likes::default();
        let (id, _) = l.start(Svc::Spotify, Svc::Ytm, "Song", "Band", None, 0).unwrap();
        l.answer(Svc::Spotify, id, Ok(vec![m(0, false), m(1, false)]), false);
        l.pick(id, 1, 0).unwrap();
        assert_eq!(l.searching(), Some(Svc::Spotify), "its page is still asked for the rest");
        l.saved(Svc::Spotify, id, 1, true);
        assert!(!l.answer(Svc::Spotify, id, Ok(vec![m(0, false), m(7, false), m(2, false)]), false), "another order: the user's rows do not move");
        assert!(l.answer(Svc::Spotify, id, Ok((0..4).map(|i| m(i, false)).collect()), true));
        let f = l.finder.as_ref().unwrap();
        assert_eq!((f.matches.len(), f.matches[1].liked, f.status.clone()), (4, true, Status::Saved(1)), "and a liked one stays liked");
        assert_eq!(l.searching(), None);
    }

    #[test]
    fn an_already_liked_match_is_not_pressed() {
        let mut l = Likes::default();
        let (id, _) = l.start(Svc::Ytm, Svc::Spotify, "Song", "Band", None, 0).unwrap();
        l.answer(Svc::Ytm, id, Ok(vec![m(0, true), m(1, false)]), true);
        assert!(l.pick(id, 0, 0).is_none(), "pressing it again would undo or open a dialog");
        assert_eq!(l.finder.as_ref().unwrap().status, Status::Saved(0));
        assert!(l.saved_for(Svc::Ytm, &track_key("Song", "Band")));
    }

    #[test]
    fn a_like_that_does_not_take_can_be_tried_again() {
        let mut l = Likes::default();
        let (id, _) = l.start(Svc::Spotify, Svc::Ytm, "Song", "Band", None, 0).unwrap();
        l.answer(Svc::Spotify, id, Ok(vec![m(0, false), m(1, false)]), true);
        l.pick(id, 0, 0).unwrap();
        assert!(l.saved(Svc::Spotify, id, 0, false));
        assert_eq!(l.finder.as_ref().unwrap().status, Status::SaveFailed(0));
        assert!(!l.saved_for(Svc::Spotify, &track_key("Song", "Band")));
        assert!(l.pick(id, 1, 1_000).is_some(), "another pick after a failed one");
        assert!(!l.check_timeout(1_000 + SAVE_TIMEOUT_MS - 1));
        assert!(l.check_timeout(1_000 + SAVE_TIMEOUT_MS), "a press the page never confirmed");
        assert_eq!(l.finder.as_ref().unwrap().status, Status::SaveFailed(1));
        assert_eq!(l.saving(), None);
    }

    #[test]
    fn slow_or_silent_pages_time_out() {
        let mut l = Likes::default();
        l.start(Svc::Spotify, Svc::Ytm, "Song", "Band", Some("edited query".into()), 1_000).unwrap();
        assert_eq!(l.finder.as_ref().unwrap().query, "edited query");
        assert!(!l.check_timeout(1_000 + TIMEOUT_MS - 1));
        assert!(l.check_timeout(1_000 + TIMEOUT_MS));
        assert_eq!(l.finder.as_ref().unwrap().status, Status::Failed("No answer from the page".into()));
        let (id, _) = l.start(Svc::Spotify, Svc::Ytm, "Song", "Band", None, 0).unwrap();
        l.answer(Svc::Spotify, id, Ok(vec![m(0, false)]), false);
        assert!(l.check_timeout(TIMEOUT_MS));
        assert_eq!(l.finder.as_ref().unwrap().status, Status::Ready, "what it found so far is what it found");
        assert!(l.close());
        assert!(!l.close());
    }

    #[test]
    fn an_error_after_matches_changes_nothing() {
        let mut l = Likes::default();
        let (id, _) = l.start(Svc::Spotify, Svc::Ytm, "Song", "Band", None, 0).unwrap();
        l.answer(Svc::Spotify, id, Ok(vec![m(0, false)]), true);
        assert!(!l.answer(Svc::Spotify, id, Err("x".into()), true));
        let (id2, _) = l.start(Svc::Spotify, Svc::Ytm, "Song", "Band", None, 0).unwrap();
        assert!(id2 != id);
        assert!(l.answer(Svc::Spotify, id2, Err("This page cannot search right now".into()), true));
        assert_eq!(l.to_json(None)["finder"]["error"], "This page cannot search right now");
    }
}
