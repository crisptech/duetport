//! The lyrics panel: the words the playing service itself shows for its song.
//!
//! Nothing is fetched from anywhere else. While the panel is open the playing service's page is
//! asked to open its own lyrics and send what it lists; closed, no page is asked for anything.
//! The lines live in memory for the song playing and are never saved or logged.
//!
//! - What a page sends is kept only for the song it names, so one song's words never show under
//!   another's title (the pages keep the last song's lyrics around for a moment, or for good).
//! - Spotify gives each line its start time; the frame lights the line from its own clock.
//!   YouTube Music gives plain text, shown without any made-up timing.

use crate::likes::track_key;
use crate::state::Player;
use crate::svc::Svc;
use serde_json::{Value, json};

pub const MAX_LINES: usize = 500;
pub const MAX_LINE_CHARS: usize = 500;
/// A page that has not said anything about the song by then is shown as failed. What it says
/// later still counts.
pub const TIMEOUT_MS: u64 = 10_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub text: String,
    /// Seconds into the song, when the service says.
    pub start: Option<f64>,
}

/// What a page found for its playing song.
#[derive(Clone, Debug, PartialEq)]
pub enum Found {
    /// `jump`: the page can move the song to one of the lines.
    Lines { lines: Vec<Line>, credit: String, jump: bool },
    /// The service lists no lyrics for this song.
    None,
    /// The service shows lyrics only to signed-in users.
    SignIn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// No song to show lyrics for.
    Nothing,
    Ad,
    Loading,
    Ready,
    None,
    SignIn,
    Failed,
}

impl Status {
    pub fn key(self) -> &'static str {
        match self {
            Status::Nothing => "nothing",
            Status::Ad => "ad",
            Status::Loading => "loading",
            Status::Ready => "ready",
            Status::None => "none",
            Status::SignIn => "signin",
            Status::Failed => "failed",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Lyrics {
    pub open: bool,
    /// The song asked about: its service, key (`track_key`), title and artist.
    song: Option<(Svc, String, String, String)>,
    found: Option<Found>,
    since_ms: u64,
    failed: bool,
    in_ad: bool,
    /// What each page's current document was last told (watching or not).
    told: crate::svc::PerSvc<bool>,
    /// Counts changes, so the frame redraws the lines only when they are new ones.
    v: u32,
}

/// Every line has a start, in order: the lines can follow the song.
fn timed(lines: &[Line]) -> bool {
    let starts: Vec<f64> = lines.iter().filter_map(|l| l.start).collect();
    starts.len() == lines.len() && starts.windows(2).all(|w| w[0] <= w[1]) && starts.last().is_some_and(|s| *s > 0.0)
}

impl Lyrics {
    pub fn status(&self) -> Status {
        match (&self.song, &self.found) {
            _ if self.in_ad => Status::Ad,
            (None, _) => Status::Nothing,
            (_, Some(Found::Lines { .. })) => Status::Ready,
            (_, Some(Found::None)) => Status::None,
            (_, Some(Found::SignIn)) => Status::SignIn,
            _ if self.failed => Status::Failed,
            _ => Status::Loading,
        }
    }

    /// The page still to answer about this song. The app polls it meanwhile: a hidden, silent
    /// page's own timers can be slowed to one a minute.
    pub fn waiting(&self) -> Option<Svc> {
        (self.open && self.status() == Status::Loading).then(|| self.song.as_ref().map(|s| s.0)).flatten()
    }

    /// A service's page loaded anew: that document has not been told anything.
    pub fn page_reset(&mut self, svc: Svc) {
        self.told[svc.idx()] = false;
    }

    fn forget(&mut self) {
        self.song = None;
        self.found = None;
        self.failed = false;
        self.in_ad = false;
        self.v = self.v.wrapping_add(1);
    }

    /// Called on every tick and after page messages. Returns the pages to tell (watch or stop),
    /// and whether what the panel shows changed.
    pub fn sync(&mut self, player: &Player, now_ms: u64) -> (Vec<(Svc, bool)>, bool) {
        let np = if self.open { player.now_playing(now_ms) } else { None };
        let want = np.as_ref().map(|n| n.svc);
        let mut tell = Vec::new();
        for svc in Svc::ALL {
            let on = want == Some(svc);
            if self.told[svc.idx()] != on && player.get(svc).loaded {
                self.told[svc.idx()] = on;
                tell.push((svc, on));
            }
        }
        let before = (self.status(), self.v);
        match np {
            Some(n) if n.in_ad => self.in_ad = true,
            Some(n) => {
                self.in_ad = false;
                match n.track.filter(|t| !t.title.is_empty()) {
                    Some(t) => {
                        let key = track_key(&t.title, &t.artist);
                        if self.song.as_ref().is_none_or(|s| s.0 != n.svc || s.1 != key) {
                            self.forget();
                            self.song = Some((n.svc, key, t.title, t.artist));
                            self.since_ms = now_ms;
                        }
                    }
                    None if self.song.is_some() => self.forget(),
                    None => {}
                }
            }
            None if self.song.is_some() || self.in_ad => self.forget(),
            None => {}
        }
        if self.status() == Status::Loading && now_ms.saturating_sub(self.since_ms) >= TIMEOUT_MS {
            self.failed = true;
        }
        (tell, before != (self.status(), self.v))
    }

    /// A page says what it found for the song `title` by `artist`. Returns whether it counts.
    pub fn page(&mut self, svc: Svc, title: &str, artist: &str, found: Found) -> bool {
        let key = track_key(title, artist);
        if !self.open || self.song.as_ref().is_none_or(|s| s.0 != svc || s.1 != key) || self.found.as_ref() == Some(&found) {
            return false;
        }
        self.found = Some(found);
        self.v = self.v.wrapping_add(1);
        true
    }

    /// The page to ask to move its song to line `i` of what is shown (version `v`).
    pub fn jump(&self, v: u32, i: usize) -> Option<(Svc, usize)> {
        match (&self.song, &self.found) {
            (Some(s), Some(Found::Lines { lines, jump: true, .. })) if self.open && !self.in_ad && v == self.v && i < lines.len() && timed(lines) => Some((s.0, i)),
            _ => None,
        }
    }

    /// How many lines are shown, and whether they follow the song (for the log: never the words).
    pub fn counts(&self) -> (usize, bool) {
        match &self.found {
            Some(Found::Lines { lines, .. }) => (lines.len(), timed(lines)),
            _ => (0, false),
        }
    }

    pub fn to_json(&self) -> Value {
        let (svc, title, artist) = self.song.as_ref().map_or((None, "", ""), |s| (Some(s.0.key()), &s.2, &s.3));
        let mut j = json!({ "v": self.v, "status": self.status().key(), "svc": svc, "title": title, "artist": artist, "lines": [], "credit": "", "timed": false, "jump": false });
        if let (Status::Ready, Some(Found::Lines { lines, credit, jump })) = (self.status(), &self.found) {
            let timed = timed(lines);
            j["timed"] = json!(timed);
            j["jump"] = json!(timed && *jump);
            j["credit"] = json!(credit);
            j["lines"] = lines.iter().map(|l| json!([if timed { l.start } else { None }, l.text])).collect();
        }
        j
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{PageMsg, Track};

    fn track(title: &str) -> PageMsg {
        PageMsg::Meta(Some(Track { title: title.into(), artist: "A".into(), ..Default::default() }))
    }

    fn plays(p: &mut Player, svc: Svc, title: &str) {
        p.page(svc, PageMsg::Ready, 0);
        p.page(svc, track(title), 0);
        p.page(svc, PageMsg::Playback { playing: true, t: Some(0.0), d: Some(200.0) }, 0);
    }

    fn lines(starts: &[Option<f64>]) -> Found {
        Found::Lines { lines: starts.iter().enumerate().map(|(i, s)| Line { text: format!("line {i}"), start: *s }).collect(), credit: "Source".into(), jump: true }
    }

    fn open() -> (Player, Lyrics) {
        let mut p = Player::new(Svc::Ytm, false);
        plays(&mut p, Svc::Spotify, "One");
        let mut l = Lyrics { open: true, ..Default::default() };
        assert_eq!(l.sync(&p, 0), (vec![(Svc::Spotify, true)], true));
        assert_eq!(l.status(), Status::Loading);
        (p, l)
    }

    #[test]
    fn nothing_is_asked_while_the_panel_is_closed() {
        let mut p = Player::new(Svc::Ytm, false);
        plays(&mut p, Svc::Spotify, "One");
        let mut l = Lyrics::default();
        assert_eq!(l.sync(&p, 0), (vec![], false));
        assert!(!l.page(Svc::Spotify, "One", "A", Found::None), "and nothing is taken");
        assert_eq!(l.waiting(), None);
    }

    #[test]
    fn closing_tells_the_page_and_forgets_the_words() {
        let (p, mut l) = open();
        assert!(l.page(Svc::Spotify, "One", "A", lines(&[Some(0.0), Some(4.0)])));
        assert_eq!((l.status(), l.counts()), (Status::Ready, (2, true)));
        l.open = false;
        assert_eq!(l.sync(&p, 10).0, [(Svc::Spotify, false)]);
        assert_eq!((l.status(), l.counts()), (Status::Nothing, (0, false)));
    }

    #[test]
    fn words_are_kept_only_for_the_song_they_name() {
        let (mut p, mut l) = open();
        assert!(!l.page(Svc::Spotify, "Other", "A", lines(&[None])));
        assert!(!l.page(Svc::Ytm, "One", "A", lines(&[None])), "another service's page");
        assert!(l.page(Svc::Spotify, " one ", "a", lines(&[None])), "same song, as track_key compares");
        assert!(!l.page(Svc::Spotify, "One", "A", lines(&[None])), "said again: no change");
        p.page(Svc::Spotify, track("Two"), 0);
        assert!(l.sync(&p, 20).1);
        assert_eq!((l.status(), l.counts().0), (Status::Loading, 0), "the old words go with the old song");
        assert!(!l.page(Svc::Spotify, "One", "A", lines(&[None])));
    }

    #[test]
    fn a_hand_off_moves_the_watch_to_the_other_page() {
        let (mut p, mut l) = open();
        plays(&mut p, Svc::Ytm, "Two");
        assert_eq!(l.sync(&p, 5).0, [(Svc::Ytm, true), (Svc::Spotify, false)]);
        assert_eq!(l.waiting(), Some(Svc::Ytm));
        l.page_reset(Svc::Ytm);
        assert_eq!(l.sync(&p, 6).0, [(Svc::Ytm, true)], "a reloaded page is told again");
    }

    #[test]
    fn an_ad_hides_the_words_and_they_come_back_after_it() {
        let (mut p, mut l) = open();
        l.page(Svc::Spotify, "One", "A", lines(&[Some(1.0)]));
        p.page(Svc::Spotify, PageMsg::AdHint(true), 0);
        assert!(l.sync(&p, 1).1);
        assert_eq!(l.status(), Status::Ad);
        assert_eq!(l.to_json()["lines"], json!([]));
        assert_eq!(l.jump(l.v, 0), None);
        p.page(Svc::Spotify, PageMsg::AdHint(false), 0);
        assert!(l.sync(&p, 2).1);
        assert_eq!(l.status(), Status::Ready);
    }

    #[test]
    fn a_silent_page_fails_after_a_while_and_a_late_answer_still_counts() {
        let (p, mut l) = open();
        assert!(!l.sync(&p, TIMEOUT_MS - 1).1);
        assert!(l.sync(&p, TIMEOUT_MS).1);
        assert_eq!(l.status(), Status::Failed);
        assert!(l.page(Svc::Spotify, "One", "A", Found::None));
        assert_eq!(l.status(), Status::None);
        assert!(l.page(Svc::Spotify, "One", "A", lines(&[None])), "the page found them after all");
        assert_eq!(l.status(), Status::Ready);
    }

    #[test]
    fn lines_follow_the_song_only_with_a_start_on_every_line_in_order() {
        let (_, mut l) = open();
        for (starts, follows) in [
            (vec![Some(0.0), Some(0.0), Some(31.0)], true),
            (vec![Some(0.0), Some(0.0)], false),
            (vec![Some(1.0), None], false),
            (vec![Some(5.0), Some(1.0)], false),
            (vec![None, None], false),
        ] {
            l.page(Svc::Spotify, "One", "A", lines(&starts));
            let j = l.to_json();
            assert_eq!((j["timed"].as_bool(), j["jump"].as_bool()), (Some(follows), Some(follows)), "{starts:?}");
            assert_eq!(l.jump(l.v, 0).is_some(), follows);
            assert_eq!(j["lines"][0][0].is_null(), !follows, "no half timing in the frame");
        }
    }

    #[test]
    fn a_jump_goes_to_the_lines_on_show_only() {
        let (_, mut l) = open();
        l.page(Svc::Spotify, "One", "A", lines(&[Some(0.0), Some(4.0)]));
        assert_eq!(l.jump(l.v, 1), Some((Svc::Spotify, 1)));
        assert_eq!(l.jump(l.v, 2), None);
        assert_eq!(l.jump(l.v.wrapping_sub(1), 1), None, "the list changed under the click");
    }
}
