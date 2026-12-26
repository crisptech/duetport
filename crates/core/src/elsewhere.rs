//! Playing a song from another service when its own cannot.
//!
//! A lookup searches the other services in place (their own search pages, like the heart's list)
//! and compares what they list (`matching`). A sure match plays by itself; anything that only
//! looks alike is offered to the user; nothing else happens. The user's own searches go first,
//! and no page is asked while it plays an ad (the app holds the questions back then).

use crate::matching::{self, Verdict};
use crate::queue::NewItem;
use crate::search::{self, Hit};
use crate::svc::Svc;
use serde_json::{Value, json};

/// Most matches offered.
pub const MAX_OFFERS: usize = 5;
/// A page that has not answered by then counts as having nothing.
pub const PAGE_MS: u64 = 12_000;
/// The whole lookup ends by then, whatever is still out.
pub const TOTAL_MS: u64 = 25_000;
/// How long the dock says what happened (an offer stays longer).
pub const NOTE_MS: u64 = 12_000;
pub const OFFER_MS: u64 = 60_000;

/// Why a song cannot play in its own service.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// The service is switched off.
    Off,
    /// Its page could not be loaded.
    PageDown,
    /// Only for a paid account (SoundCloud Go+).
    Paid,
    /// It was asked for and did not start.
    NoStart,
    /// Nothing is wrong: the user wants it from another service.
    Asked,
}

impl Why {
    fn text(self, svc: Svc) -> String {
        let l = svc.label();
        match self {
            Why::Off => format!("{l} is switched off"),
            Why::PageDown => format!("{l} could not be loaded"),
            Why::Paid => format!("{l} wants a paid account for it"),
            Why::NoStart => format!("it would not start in {l}"),
            Why::Asked => String::new(),
        }
    }
}

/// Who waits for the answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum For {
    /// The queue's song in progress (its item id).
    Queue(u32),
    /// The user, in the "Play on..." list.
    User,
}

#[derive(Clone, Debug, PartialEq)]
enum Page {
    /// Not asked yet (the page is busy or plays an ad).
    Waiting,
    Asked { id: u32, at: u64 },
    Done,
}

#[derive(Clone, Debug, PartialEq)]
struct Job {
    song: NewItem,
    why: Why,
    who: For,
    query: String,
    since: u64,
    pages: Vec<(Svc, Page)>,
    found: Vec<(Verdict, NewItem)>,
}

/// What a lookup came to.
#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    Sure { who: For, song: NewItem },
    /// Only look-alikes (offered now), or nothing at all (0).
    Unsure { who: For, offers: usize },
}

/// The "Play on..." list, or the look-alikes of a song that did not play.
#[derive(Clone, Debug, PartialEq)]
struct Offer {
    song: NewItem,
    why: Why,
    /// The service looked in now.
    looking: Option<Svc>,
    /// A lookup came back with nothing.
    none: bool,
    matches: Vec<NewItem>,
}

#[derive(Clone, Debug, PartialEq)]
struct Note {
    text: String,
    act: Act,
    until: u64,
}

/// The button next to the dock's note.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    None,
    Undo,
    Pick,
}

#[derive(Clone, Debug, Default)]
pub struct Elsewhere {
    next_id: u32,
    job: Option<Job>,
    offer: Option<Offer>,
    /// The list is open over the page.
    pub open: bool,
    note: Option<Note>,
    /// Matches the user undid: (the song's own link, the match's link).
    refused: Vec<(String, String)>,
}

impl Elsewhere {
    /// Looks for `song` in these services. A lookup in progress is dropped.
    /// Returns false when there is nothing to look for or nowhere to look.
    pub fn look(&mut self, song: NewItem, why: Why, who: For, places: Vec<Svc>, now: u64) -> bool {
        let Some(query) = crate::likes::like_query(song.svc, &song.title, &song.artist) else { return false };
        if places.is_empty() {
            return false;
        }
        if who == For::User
            && let Some(o) = self.offer.as_mut()
        {
            o.looking = places.first().copied();
            o.none = false;
            o.matches.clear();
        }
        let pages = places.into_iter().map(|s| (s, Page::Waiting)).collect();
        self.job = Some(Job { song, why, who, query, since: now, pages, found: Vec::new() });
        true
    }

    /// Who the lookup in progress is for.
    pub fn looking(&self) -> Option<For> {
        self.job.as_ref().map(|j| j.who)
    }

    /// The services whose page is searching for it now (the app keeps polling them).
    pub fn asked(&self) -> Vec<Svc> {
        self.job.iter().flat_map(|j| &j.pages).filter(|p| matches!(p.1, Page::Asked { .. })).map(|p| p.0).collect()
    }

    /// The searches to send now: to every page still waiting that is `free`.
    pub fn send(&mut self, free: impl Fn(Svc) -> bool, now: u64) -> Vec<search::Dispatch> {
        let Some(j) = self.job.as_mut() else { return Vec::new() };
        let mut out = Vec::new();
        for (svc, p) in j.pages.iter_mut().filter(|p| p.1 == Page::Waiting) {
            if free(*svc) {
                self.next_id = self.next_id.wrapping_add(1).max(1);
                *p = Page::Asked { id: self.next_id, at: now };
                out.push(search::Dispatch { svc: *svc, id: self.next_id, query: j.query.clone() });
            }
        }
        out
    }

    /// The user's own search took this page over: ask again later.
    pub fn interrupted(&mut self, svc: Svc) {
        for p in self.job.iter_mut().flat_map(|j| j.pages.iter_mut()).filter(|p| p.0 == svc && matches!(p.1, Page::Asked { .. })) {
            p.1 = Page::Waiting;
        }
    }

    /// A service is gone (switched off, reloaded): it answers nothing more.
    pub fn gone(&mut self, svc: Svc) {
        for p in self.job.iter_mut().flat_map(|j| j.pages.iter_mut()).filter(|p| p.0 == svc) {
            p.1 = Page::Done;
        }
    }

    /// A page's results. `None` while the lookup goes on.
    pub fn answer(&mut self, svc: Svc, id: u32, hits: &[Hit], done: bool, now: u64) -> Option<Answer> {
        let j = self.job.as_mut()?;
        let page = j.pages.iter_mut().find(|p| p.0 == svc && matches!(p.1, Page::Asked { id: i, .. } if i == id))?;
        if done {
            page.1 = Page::Done;
        }
        let refused = &self.refused;
        let (own, svc_hits) = (&j.song.link, matching::rank(&j.song.title, &j.song.artist, hits));
        j.found.retain(|(_, s)| s.svc != svc);
        j.found.extend(svc_hits.into_iter().filter_map(|(v, h)| {
            let link = h.link.clone()?;
            let no = refused.iter().any(|(a, b)| a == own && *b == link);
            (!no).then(|| (v, NewItem { svc, link, title: h.title.clone(), artist: matching::first_artist(&h.subtitle).to_string(), art: h.art.clone() }))
        }));
        self.settle(now)
    }

    /// Ends pages that say nothing, and the lookup when its time is up.
    pub fn tick(&mut self, now: u64) -> Option<Answer> {
        if self.note.as_ref().is_some_and(|n| now >= n.until) {
            self.note = None;
        }
        let j = self.job.as_mut()?;
        let over = now.saturating_sub(j.since) >= TOTAL_MS;
        for p in &mut j.pages {
            if over || matches!(p.1, Page::Asked { at, .. } if now.saturating_sub(at) >= PAGE_MS) {
                p.1 = Page::Done;
            }
        }
        self.settle(now)
    }

    /// The first sure match wins; without one, the end of the last page decides.
    fn settle(&mut self, now: u64) -> Option<Answer> {
        let j = self.job.as_ref()?;
        if let Some((_, song)) = j.found.iter().find(|f| f.0 == Verdict::Sure) {
            let song = song.clone();
            let j = self.job.take()?;
            if j.why != Why::Asked {
                self.say(format!("Playing from {}: {}.", song.svc.label(), j.why.text(j.song.svc)), Act::Undo, now + NOTE_MS);
            }
            if j.who == For::User {
                self.close();
            }
            return Some(Answer::Sure { who: j.who, song });
        }
        if j.pages.iter().any(|p| p.1 != Page::Done) {
            return None;
        }
        let j = self.job.take()?;
        let mut by_page = j.found;
        by_page.truncate(MAX_OFFERS * 2);
        let matches: Vec<NewItem> = by_page.into_iter().map(|f| f.1).take(MAX_OFFERS).collect();
        let offers = matches.len();
        if j.who == For::User {
            if let Some(o) = self.offer.as_mut() {
                (o.looking, o.none, o.matches) = (None, offers == 0, matches);
            }
        } else if offers > 0 {
            self.say(format!("\"{}\": {}.", j.song.title, j.why.text(j.song.svc)), Act::Pick, now + OFFER_MS);
            self.offer = Some(Offer { song: j.song, why: j.why, looking: None, none: false, matches });
        } else {
            self.say(format!("\"{}\": {}, and no other service has it.", j.song.title, j.why.text(j.song.svc)), Act::None, now + NOTE_MS);
        }
        Some(Answer::Unsure { who: j.who, offers })
    }

    /// Drops a lookup nobody waits for any more.
    pub fn cancel(&mut self) -> bool {
        self.job.take().is_some()
    }

    fn say(&mut self, text: String, act: Act, until: u64) {
        self.note = Some(Note { text, act, until });
    }

    /// Opens "Play on..." for a song.
    pub fn ask(&mut self, song: NewItem) {
        self.offer = Some(Offer { song, why: Why::Asked, looking: None, none: false, matches: Vec::new() });
        self.open = true;
    }

    /// Opens the offered look-alikes.
    pub fn show_offer(&mut self) -> bool {
        self.open = self.offer.is_some();
        self.open
    }

    pub fn close(&mut self) -> bool {
        if self.job.as_ref().is_some_and(|j| j.who == For::User) {
            self.job = None;
        }
        if self.open && self.offer.as_ref().is_some_and(|o| o.why == Why::Asked) {
            self.offer = None;
        }
        std::mem::take(&mut self.open)
    }

    /// The song the open list is about.
    pub fn song(&self) -> Option<&NewItem> {
        self.offer.as_ref().map(|o| &o.song)
    }

    /// The user picked match `n`: it plays now.
    pub fn pick(&mut self, n: usize) -> Option<NewItem> {
        let song = self.offer.as_ref()?.matches.get(n)?.clone();
        self.offer = None;
        self.note = None;
        self.open = false;
        Some(song)
    }

    /// The user undid a sure match: it is not taken again for that song.
    pub fn refuse(&mut self, own: &str, other: &str) {
        self.note = None;
        self.refused.push((own.into(), other.into()));
        if self.refused.len() > 100 {
            self.refused.remove(0);
        }
    }

    pub fn forget_note(&mut self) {
        self.note = None;
    }

    /// The dock's note and the open list. No links: the window never needs them.
    pub fn to_json(&self, on: &[Svc]) -> Value {
        let list = self.offer.as_ref().filter(|_| self.open).map(|o| {
            json!({
                "svc": o.song.svc.key(), "title": o.song.title, "artist": o.song.artist, "art": o.song.art,
                "why": if o.why == Why::Asked { String::new() } else { o.why.text(o.song.svc) },
                "on": on.iter().filter(|s| **s != o.song.svc).map(|s| s.key()).collect::<Vec<_>>(),
                "looking": o.looking.map(Svc::key), "none": o.none,
                "matches": o.matches.iter().map(|m| json!({ "svc": m.svc.key(), "title": m.title, "artist": m.artist, "art": m.art })).collect::<Vec<_>>(),
            })
        });
        json!({
            "on": on.iter().map(|s| s.key()).collect::<Vec<_>>(),
            "looking": self.job.as_ref().filter(|j| j.who != For::User).map(|j| j.song.title.as_str()),
            "note": self.note.as_ref().map(|n| json!({ "text": n.text, "act": match n.act { Act::None => "", Act::Undo => "undo", Act::Pick => "pick" } })),
            "list": list,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search::Kind;

    fn song() -> NewItem {
        NewItem { svc: Svc::SoundCloud, link: "/a/creep".into(), title: "Creep".into(), artist: "Radiohead".into(), art: None }
    }

    fn hit(title: &str, artist: &str, k: u32) -> Hit {
        Hit { kind: Kind::Song, title: title.into(), subtitle: format!("{artist} · Album"), art: None, explicit: false, link: Some(format!("/track/{k}")), paid: false, idx: k }
    }

    fn started(who: For, places: &[Svc]) -> (Elsewhere, Vec<search::Dispatch>) {
        let mut e = Elsewhere::default();
        assert!(e.look(song(), Why::NoStart, who, places.to_vec(), 0));
        let d = e.send(|_| true, 0);
        (e, d)
    }

    #[test]
    fn a_sure_match_wins_at_once_and_says_why() {
        let (mut e, d) = started(For::Queue(7), &[Svc::Ytm, Svc::Spotify]);
        assert_eq!(d.len(), 2);
        assert_eq!(d[0].query, "Creep Radiohead");
        assert_eq!(e.asked(), [Svc::Ytm, Svc::Spotify]);
        assert_eq!(e.answer(Svc::Ytm, d[0].id, &[hit("Creep (Live)", "Radiohead", 1)], true, 10), None, "the other page may be sure");
        assert_eq!(e.answer(Svc::Spotify, d[1].id + 9, &[hit("Creep", "Radiohead", 2)], true, 10), None, "an old search");
        let Some(Answer::Sure { who, song }) = e.answer(Svc::Spotify, d[1].id, &[hit("Creep", "TLC", 3), hit("Creep", "Radiohead", 2)], false, 10) else { panic!() };
        assert_eq!((who, song.svc, song.link.as_str(), song.artist.as_str()), (For::Queue(7), Svc::Spotify, "/track/2", "Radiohead"));
        assert_eq!(e.looking(), None);
        let j = e.to_json(&[]);
        assert_eq!(j["note"]["text"], "Playing from Spotify: it would not start in SoundCloud.");
        assert_eq!(j["note"]["act"], "undo");
        assert_eq!(e.tick(10 + NOTE_MS), None);
        assert!(e.to_json(&[])["note"].is_null(), "the note goes by itself");
    }

    #[test]
    fn look_alikes_are_offered_and_never_played_alone() {
        let (mut e, d) = started(For::Queue(7), &[Svc::Ytm]);
        let hits: Vec<Hit> = (0..8).map(|k| hit("Creep (Live)", "Radiohead", k)).collect();
        assert_eq!(e.answer(Svc::Ytm, d[0].id, &hits, false, 5), None, "the page is still filling in");
        assert_eq!(e.answer(Svc::Ytm, d[0].id, &hits, true, 5), Some(Answer::Unsure { who: For::Queue(7), offers: MAX_OFFERS }));
        assert!(e.to_json(&[])["list"].is_null(), "the list waits for the user");
        assert_eq!(e.to_json(&[])["note"]["act"], "pick");
        assert!(e.show_offer());
        let j = e.to_json(&[Svc::Ytm, Svc::SoundCloud]);
        assert_eq!((j["list"]["matches"].as_array().unwrap().len(), &j["list"]["on"]), (MAX_OFFERS, &json!(["ytm"])));
        assert_eq!(j["on"], json!(["ytm", "soundcloud"]));
        assert!(!j.to_string().contains("/track/"), "no links in the window");
        assert_eq!(e.pick(1).unwrap().link, "/track/1");
        assert!(!e.open && e.pick(1).is_none());
    }

    #[test]
    fn silence_ends_the_lookup() {
        let (mut e, _) = started(For::Queue(7), &[Svc::Ytm]);
        assert_eq!(e.tick(PAGE_MS - 1), None);
        assert_eq!(e.tick(PAGE_MS), Some(Answer::Unsure { who: For::Queue(7), offers: 0 }));
        // A page that is never free.
        let mut e = Elsewhere::default();
        e.look(song(), Why::Off, For::Queue(7), vec![Svc::Ytm], 0);
        assert!(e.send(|_| false, 0).is_empty());
        assert_eq!(e.tick(TOTAL_MS - 1), None);
        assert_eq!(e.tick(TOTAL_MS), Some(Answer::Unsure { who: For::Queue(7), offers: 0 }));
        assert_eq!(e.to_json(&[])["note"]["text"], "\"Creep\": SoundCloud is switched off, and no other service has it.");
    }

    #[test]
    fn the_users_own_search_goes_first() {
        let (mut e, d) = started(For::Queue(7), &[Svc::Ytm]);
        e.interrupted(Svc::Ytm);
        assert_eq!(e.answer(Svc::Ytm, d[0].id, &[hit("Creep", "Radiohead", 2)], true, 5), None, "that search was replaced");
        assert!(e.send(|_| false, 5).is_empty());
        let again = e.send(|_| true, 900);
        assert_eq!(again.len(), 1);
        assert!(e.answer(Svc::Ytm, again[0].id, &[hit("Creep", "Radiohead", 2)], true, 950).is_some());
    }

    #[test]
    fn an_undone_match_is_not_taken_again() {
        let mut e = Elsewhere::default();
        e.refuse("/a/creep", "/track/2");
        e.look(song(), Why::NoStart, For::Queue(1), vec![Svc::Ytm], 0);
        let d = e.send(|_| true, 0);
        assert_eq!(e.answer(Svc::Ytm, d[0].id, &[hit("Creep", "Radiohead", 2)], true, 1), Some(Answer::Unsure { who: For::Queue(1), offers: 0 }));
    }

    #[test]
    fn play_on_lists_what_it_found_or_says_nothing_was() {
        let mut e = Elsewhere::default();
        e.ask(song());
        assert!(e.look(song(), Why::Asked, For::User, vec![Svc::Spotify], 0));
        assert_eq!(e.to_json(&[Svc::Ytm])["list"]["looking"], "spotify");
        let d = e.send(|_| true, 0);
        assert_eq!(e.answer(Svc::Spotify, d[0].id, &[], true, 1), Some(Answer::Unsure { who: For::User, offers: 0 }));
        assert_eq!(e.to_json(&[])["list"]["none"], true);
        assert!(e.to_json(&[])["note"].is_null());
        e.look(song(), Why::Asked, For::User, vec![Svc::Ytm], 2);
        let d = e.send(|_| true, 2);
        assert!(matches!(e.answer(Svc::Ytm, d[0].id, &[hit("Creep", "Radiohead", 2)], true, 3), Some(Answer::Sure { who: For::User, .. })));
        assert!(!e.open, "a sure match closes the list");
        e.ask(song());
        e.look(song(), Why::Asked, For::User, vec![Svc::Ytm], 4);
        assert!(e.close());
        assert_eq!(e.looking(), None, "closing stops looking");
    }
}
