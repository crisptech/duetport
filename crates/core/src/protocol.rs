//! Messages from the pages (adapters, frame, mini player) and the origin checks on them.
//!
//! Every message arrives as JSON over wry's IPC with the sending document's URL. Ad iframes and
//! other frames can reach the same channel, so the URL is checked before anything is parsed.

use crate::layout::Rect;
use crate::likes::{self, Match};
use crate::lyrics;
use crate::mixes::{self, PageSongs};
use crate::queue::NewItem;
use crate::sleep::SleepSet;
use crate::search::{self, Hit, Kind};
use crate::svc::{ServiceConfig, Svc};
use serde_json::Value;

/// Our own pages are served from these custom-protocol origins.
pub const FRAME_ORIGIN: &str = "http://duetport.localhost";

const MAX_TEXT: usize = 300;
const MAX_URL: usize = 2048;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub artwork: Option<String>,
    /// The service's own link to the track, when the page knows it (see `track_link`).
    pub link: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PageMsg {
    Ready,
    /// `None` when the page cleared its metadata.
    Meta(Option<Track>),
    /// The Media Session actions the page currently handles.
    Actions(Vec<String>),
    /// From the page's main media element (not mediaSession.playbackState, which Spotify never
    /// sets). `t`/`d` in seconds when known.
    Playback { playing: bool, t: Option<f64>, d: Option<f64> },
    /// The user paused in the page itself (a real click or key came just before the stop).
    UserPause,
    /// The adapter's service-specific "an ad is on" hint.
    AdHint(bool),
    /// The service itself offers to skip the ad now (its own Skip button is up).
    AdSkippable(bool),
    /// Where that button is in the page's view (physical pixels), if a press there reaches it.
    SkipSpot(Option<Rect>),
    /// What that button says, in the site's language.
    SkipLabel(String),
    /// The button has the look it gets in a player, and has been drawn with it.
    SkipReady,
    /// What the service's own home page shows (`v` counts the page's reads, to open one later).
    Picks { v: u32, items: Vec<Hit> },
    SignedIn(Option<bool>),
    Theme(bool),
    /// What the service's search page lists for search `id`, or why it could not search.
    /// `done` false: results so far, the page is still filling in its list.
    Results { id: u32, outcome: Result<Vec<Hit>, String>, done: bool },
    /// The user pressed the search shortcut (Ctrl+K) inside the page.
    SearchKey,
    /// The page offers no Play for this song (paid accounts only).
    CannotPlay(String),
    /// Whether the playing song is in the user's liked songs on this site (`None`: the page
    /// shows no like button for it, e.g. signed out).
    Liked(Option<bool>),
    /// What a page lists for a song another service cannot play (`elsewhere`).
    LookResults { id: u32, hits: Vec<Hit>, done: bool },
    /// The songs this page lists for like search `id` (see `likes`).
    LikeMatches { id: u32, outcome: Result<Vec<Match>, String>, done: bool },
    /// Whether pressing the like button of match `idx` of like search `id` took.
    LikeSaved { id: u32, idx: u32, ok: bool },
    /// The song came to its end. `held`: the page paused it just before the end because the host
    /// asked it to hold (a queue song or a sleep timer comes next), `left` seconds before the end;
    /// otherwise the media really ended.
    /// `forced`: the site's own pause did nothing, so the media element was paused directly.
    Ended { held: bool, left: Option<f64>, forced: bool },
    /// What the page lists as the lyrics of the song it names (see `lyrics`).
    Lyrics { title: String, artist: String, found: lyrics::Found },
    /// The user pressed Duetport's add button on a song row inside the service page.
    QueueAdd { link: String, title: String, artist: String, art: Option<String> },
    /// The page on screen is an album or playlist: its name and how many songs it says it has
    /// (`None`: it is some other page).
    ListPage(Option<(String, Option<u32>)>),
    /// Songs read so far of read `id`.
    PageProgress { id: u32, count: u32 },
    /// Read `id` is done.
    PageSongs { id: u32, songs: PageSongs },
}

/// Splits `scheme://host[:port]/...` and returns (scheme, lowercased host).
pub fn scheme_host(url: &str) -> Option<(String, String)> {
    let (scheme, rest) = url.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let authority = authority.rsplit('@').next()?; // drop userinfo
    let host = match authority.strip_prefix('[') {
        Some(v6) => v6.split(']').next()?.to_string(),
        None => authority.split(':').next()?.to_string(),
    };
    if host.is_empty() {
        return None;
    }
    Some((scheme.to_ascii_lowercase(), host.to_ascii_lowercase()))
}

/// True when `source` (the sending document's URL) belongs to this service.
pub fn service_source_ok(source: &str, cfg: &ServiceConfig) -> bool {
    let Some((scheme, host)) = scheme_host(source) else { return false };
    let scheme_ok = scheme == "https" || (!cfg.https_only && scheme == "http" && host.ends_with(".localhost"));
    scheme_ok && cfg.hosts.contains(&host)
}

/// True when `source` is one of our own pages (frame or mini player).
pub fn frame_source_ok(source: &str) -> bool {
    matches!(scheme_host(source), Some((s, h)) if s == "http" && h == "duetport.localhost")
}

/// True when a popup to `url` may open inside the app (sign-in hosts only).
pub fn popup_ok(url: &str, cfg: &ServiceConfig) -> bool {
    matches!(scheme_host(url), Some((s, h)) if s == "https" && cfg.popup_hosts.contains(&h))
}

/// SoundCloud's sign-in opens an empty window first and sends it to Google or Apple a moment later.
/// An empty popup is allowed only when the frame asking for it (`opener`, its address) is itself a
/// sign-in page, so an ad frame cannot open one.
pub fn blank_popup_ok(url: &str, opener: &str, cfg: &ServiceConfig) -> bool {
    matches!(url, "" | "about:blank") && cfg.svc == Svc::SoundCloud && popup_ok(opener, cfg)
}

fn text(v: &Value) -> String {
    clean_text(v.as_str().unwrap_or(""))
}

/// Trimmed and cut to the length kept of any text from a page or a file.
pub fn clean_text(s: &str) -> String {
    s.trim().chars().take(MAX_TEXT).collect()
}

fn num(v: &Value) -> Option<f64> {
    v.as_f64().filter(|x| x.is_finite() && *x >= 0.0)
}

/// Only http(s) images, and plain http only from a `.localhost` host (the fixture).
pub fn image_url(src: &str) -> Option<String> {
    if src.len() > MAX_URL {
        return None;
    }
    let (scheme, host) = scheme_host(src)?;
    let ok = scheme == "https" || (scheme == "http" && host.ends_with(".localhost"));
    ok.then(|| src.to_string())
}

/// Picks the artwork closest to 300 px wide (big enough for the bar and mini player, not huge).
fn pick_artwork(list: &Value) -> Option<String> {
    let arr = list.as_array()?;
    let mut best: Option<(u32, String)> = None;
    for a in arr {
        let Some(src) = a.get("src").and_then(Value::as_str).and_then(image_url) else { continue };
        let w = a
            .get("sizes")
            .and_then(Value::as_str)
            .and_then(|s| s.split(['x', 'X']).next())
            .and_then(|w| w.trim().trim_start_matches('t').parse::<u32>().ok()) // SoundCloud: t300x300
            .unwrap_or(0);
        let score = (w as i64 - 300).unsigned_abs() as u32;
        if best.as_ref().is_none_or(|(b, _)| score < *b) {
            best = Some((score, src));
        }
    }
    best.map(|(_, s)| s)
}

/// Most picks kept per service.
pub const MAX_PICKS: usize = 12;

/// A track link as the services write them, and nothing else: YouTube Music
/// `watch?v=<11-ish id>`, Spotify `/track/<id>` or `/episode/<id>`, SoundCloud `/<user>/<track>`
/// (and not one of its own pages). Anything else is `None`, so a page can never make the app
/// open an arbitrary address.
pub fn track_link(svc: Svc, s: &str) -> Option<String> {
    let id_ok = |id: &str, extra: &[char]| (6..=40).contains(&id.len()) && id.chars().all(|c| c.is_ascii_alphanumeric() || extra.contains(&c));
    match svc {
        Svc::Ytm => {
            let id = s.strip_prefix("watch?v=")?;
            id_ok(id, &['_', '-']).then(|| s.to_string())
        }
        Svc::Spotify => {
            let id = s.strip_prefix("/track/").or_else(|| s.strip_prefix("/episode/"))?;
            id_ok(id, &[]).then(|| s.to_string())
        }
        Svc::SoundCloud => {
            let slug = |p: &str| (1..=255).contains(&p.len()) && p.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'));
            let (user, track) = s.strip_prefix('/')?.split_once('/')?;
            // SoundCloud's own pages, and the tabs of a user's page.
            const PAGES: &[&str] = &[
                "charts", "discover", "feed", "jobs", "library", "login", "logout", "messages", "notifications", "pages", "people", "popular", "search", "settings", "signin", "signup", "stations",
                "stream", "tags", "terms-of-use", "upload", "you",
            ];
            const TABS: &[&str] = &["albums", "comments", "followers", "following", "likes", "popular-tracks", "reposts", "sets", "spotlight", "stats", "toptracks", "tracks"];
            (slug(user) && slug(track) && !PAGES.contains(&user) && !TABS.contains(&track)).then(|| s.to_string())
        }
    }
}

/// A song link as a page lists it, cut down to the plain track link: YouTube Music's
/// `watch?v=<id>&list=..` keeps only the id, Spotify's `/track/<id>?si=..` and
/// SoundCloud's `/<user>/<track>?in=..` drop the query.
/// Anything that is not a song or episode link of that service is `None`.
pub fn song_link(svc: Svc, s: &str) -> Option<String> {
    if s.len() > MAX_URL {
        return None;
    }
    let s = s.trim_start_matches("https://music.youtube.com/").trim_start_matches("https://open.spotify.com").trim_start_matches("https://soundcloud.com");
    let plain = match svc {
        Svc::Ytm => s.split('&').next()?,
        Svc::Spotify | Svc::SoundCloud => s.split(['?', '#']).next()?,
    };
    track_link(svc, plain)
}

/// A song row's parts as a page reads them. `None` without a title or a link of its service.
fn parse_song(svc: Svc, v: &Value) -> Option<NewItem> {
    let title = text(&v["title"]);
    if title.is_empty() {
        return None;
    }
    Some(NewItem { svc, link: song_link(svc, v["link"].as_str()?)?, title, artist: text(&v["artist"]), art: v["art"].as_str().and_then(image_url) })
}

fn count(v: &Value) -> Option<u32> {
    u32::try_from(v.as_u64()?).ok()
}

/// Result-shaped items: no title or no usable idx, dropped.
fn parse_items(svc: Svc, items: &Value, max: usize) -> Option<Vec<Hit>> {
    Some(
        items
            .as_array()?
            .iter()
            .filter_map(|it| {
                let title = text(&it["title"]);
                let idx = u32::try_from(it["idx"].as_u64()?).ok().filter(|i| *i < 10_000)?;
                (!title.is_empty()).then(|| Hit {
                    kind: Kind::from_label(it["kind"].as_str().unwrap_or("")),
                    title,
                    subtitle: text(&it["subtitle"]),
                    art: it["art"].as_str().and_then(image_url),
                    explicit: it["explicit"].as_bool().unwrap_or(false),
                    link: it["link"].as_str().and_then(|l| song_link(svc, l)),
                    paid: it["paid"].as_bool().unwrap_or(false),
                    idx,
                })
            })
            .take(max)
            .collect(),
    )
}

/// `{"id":3,"done":true,"items":[{"kind":"song","title":"..","subtitle":"..","art":"https://..",
/// "explicit":true,"idx":0}]}` or `{"id":3,"error":"..."}`. Items without a title or a usable idx
/// are dropped. `done` defaults to true; an error is always final.
fn parse_results(svc: Svc, data: &Value) -> Option<PageMsg> {
    let id = u32::try_from(data.get("id")?.as_u64()?).ok()?;
    if let Some(e) = data.get("error").filter(|e| !e.is_null()) {
        let e = text(e);
        return Some(PageMsg::Results { id, outcome: Err(if e.is_empty() { "Search failed".into() } else { e }), done: true });
    }
    let hits = parse_items(svc, data.get("items")?, search::MAX_HITS)?;
    let done = data.get("done").and_then(Value::as_bool).unwrap_or(true);
    Some(PageMsg::Results { id, outcome: Ok(hits), done })
}

/// `{"id":2,"done":true,"items":[{"title":"..","subtitle":"..","art":"https://..","explicit":false,
/// "liked":false,"idx":0}]}` or `{"id":2,"error":"..."}`.
fn parse_like_matches(data: &Value) -> Option<PageMsg> {
    let id = u32::try_from(data.get("id")?.as_u64()?).ok()?;
    if let Some(e) = data.get("error").filter(|e| !e.is_null()) {
        let e = text(e);
        return Some(PageMsg::LikeMatches { id, outcome: Err(if e.is_empty() { "Search failed".into() } else { e }), done: true });
    }
    let matches = data
        .get("items")?
        .as_array()?
        .iter()
        .filter_map(|it| {
            let title = text(&it["title"]);
            let idx = u32::try_from(it["idx"].as_u64()?).ok().filter(|i| *i < 10_000)?;
            (!title.is_empty()).then(|| Match {
                title,
                subtitle: text(&it["subtitle"]),
                art: it["art"].as_str().and_then(image_url),
                explicit: it["explicit"].as_bool().unwrap_or(false),
                liked: it["liked"].as_bool().unwrap_or(false),
                idx,
            })
        })
        .take(likes::MAX_MATCHES)
        .collect();
    let done = data.get("done").and_then(Value::as_bool).unwrap_or(true);
    Some(PageMsg::LikeMatches { id, outcome: Ok(matches), done })
}

/// Parses an adapter message body: `{"svc":"ytm","type":"meta","data":{...}}`.
/// Returns the service the message claims and the message. Unknown types give `None`.
pub fn parse_page(body: &str) -> Option<(Svc, PageMsg)> {
    let v: Value = serde_json::from_str(body).ok()?;
    let svc = Svc::from_key(v.get("svc")?.as_str()?)?;
    let data = v.get("data").cloned().unwrap_or(Value::Null);
    let msg = match v.get("type")?.as_str()? {
        "ready" => PageMsg::Ready,
        "meta" => {
            if data.is_null() {
                PageMsg::Meta(None)
            } else {
                let t = Track {
                    title: text(&data["title"]),
                    artist: text(&data["artist"]),
                    album: text(&data["album"]),
                    artwork: pick_artwork(&data["artwork"]),
                    link: data["link"].as_str().and_then(|l| track_link(svc, l)),
                };
                if t.title.is_empty() && t.artist.is_empty() { PageMsg::Meta(None) } else { PageMsg::Meta(Some(t)) }
            }
        }
        "actions" => PageMsg::Actions(
            data["list"]
                .as_array()
                .map(|a| a.iter().filter_map(|x| x.as_str()).take(16).map(|s| text(&Value::from(s))).collect())
                .unwrap_or_default(),
        ),
        "playback" => PageMsg::Playback { playing: data["playing"].as_bool()?, t: num(&data["t"]), d: num(&data["d"]) },
        "userpause" => PageMsg::UserPause,
        "ad" => PageMsg::AdHint(data["active"].as_bool()?),
        "adskip" => PageMsg::AdSkippable(data["skippable"].as_bool()?),
        "skipspot" => PageMsg::SkipSpot(if data.is_null() { None } else { Some(parse_rect(&data)?) }),
        "skiplabel" => PageMsg::SkipLabel(data["text"].as_str()?.chars().filter(|c| !c.is_control()).take(24).collect()),
        "skipready" => PageMsg::SkipReady,
        "picks" => PageMsg::Picks { v: u32::try_from(data["v"].as_u64()?).ok()?, items: parse_items(svc, &data["items"], MAX_PICKS)? },
        "account" => PageMsg::SignedIn(data["signedIn"].as_bool()),
        "theme" => PageMsg::Theme(data["applied"].as_bool()?),
        "results" => parse_results(svc, &data)?,
        "lookResults" => match parse_results(svc, &data)? {
            PageMsg::Results { id, outcome, done } => PageMsg::LookResults { id, hits: outcome.unwrap_or_default(), done },
            m => m,
        },
        "key" if data["name"] == "search" => PageMsg::SearchKey,
        "cannotPlay" => PageMsg::CannotPlay(song_link(svc, data["link"].as_str()?)?),
        "liked" => PageMsg::Liked(data["liked"].as_bool()),
        "likeResults" => parse_like_matches(&data)?,
        "ended" => PageMsg::Ended { held: data["held"].as_bool()?, left: num(&data["left"]), forced: data["forced"].as_bool().unwrap_or(false) },
        "queueAdd" => {
            let s = parse_song(svc, &data)?;
            PageMsg::QueueAdd { link: s.link, title: s.title, artist: s.artist, art: s.art }
        }
        "listPage" => PageMsg::ListPage((!data.is_null()).then(|| (text(&data["title"]), count(&data["total"])))),
        "pageProgress" => PageMsg::PageProgress { id: count(&data["id"])?, count: count(&data["count"])? },
        "pageSongs" => PageMsg::PageSongs {
            id: count(&data["id"])?,
            songs: PageSongs {
                title: text(&data["title"]),
                total: count(&data["total"]),
                songs: data["songs"].as_array().map(|a| a.iter().filter_map(|s| parse_song(svc, s)).take(mixes::MAX_SONGS).collect()).unwrap_or_default(),
                cut: data["cut"].as_bool().unwrap_or(false),
            },
        },
        "lyrics" => {
            let found = match data["state"].as_str()? {
                "none" => lyrics::Found::None,
                "signin" => lyrics::Found::SignIn,
                "lines" => {
                    let lines: Vec<_> = data["lines"]
                        .as_array()?
                        .iter()
                        .take(lyrics::MAX_LINES)
                        .map(|l| lyrics::Line { text: l["text"].as_str().unwrap_or("").trim().chars().take(lyrics::MAX_LINE_CHARS).collect(), start: num(&l["start"]) })
                        .collect();
                    if lines.iter().all(|l| l.text.is_empty()) {
                        return None;
                    }
                    lyrics::Found::Lines { lines, credit: text(&data["credit"]), jump: data["jump"].as_bool().unwrap_or(false) }
                }
                _ => return None,
            };
            PageMsg::Lyrics { title: text(&data["title"]), artist: text(&data["artist"]), found }
        }
        "likeSaved" => PageMsg::LikeSaved {
            id: u32::try_from(data["id"].as_u64()?).ok()?,
            idx: u32::try_from(data["idx"].as_u64()?).ok()?,
            ok: data["ok"].as_bool()?,
        },
        _ => return None,
    };
    Some((svc, msg))
}

/// Commands from our own pages.
#[derive(Clone, Debug, PartialEq)]
pub enum FrameCmd {
    Ready,
    Show(Svc),
    Play(Option<Svc>),
    Pause(Option<Svc>),
    Toggle(Option<Svc>),
    Next(Option<Svc>),
    Previous(Option<Svc>),
    Mute(Svc),
    /// Duetport's own volume for a service, 0 to 2 (past 1 it is boosted).
    Volume { svc: Svc, v: f64 },
    Home(Svc),
    /// Switch a service on or off.
    Service { svc: Svc, on: bool },
    Setting { name: String, value: bool },
    SettingsPanel(bool),
    /// Open or close Home (which holds the search box).
    HomePanel(bool),
    /// Press the service's own Skip button on the ad now playing (only when it offers one).
    SkipAd(Option<Svc>),
    /// Move the playing track to this second (only offered when the page takes a seek).
    Seek(f64),
    /// Play a track from the listening history again, by its service link.
    Replay { svc: Svc, link: String },
    /// Open item `idx` of read `id` of a service's home picks.
    OpenPick { svc: Svc, id: u32, idx: u32 },
    ClearHistory,
    /// Search every service that is on (already cleaned).
    Search(String),
    /// The text to search right away (typing paused, or Enter), replacing an older running search.
    SearchNow(String),
    /// Open result `idx` of search `id` in that service.
    Pick { svc: Svc, id: u32, idx: u32 },
    /// A heart in the dock: like the song now playing in `svc` (its own service: that site's
    /// like button; another one: list its matches there). `q`: the user's own search text.
    Like { svc: Svc, q: Option<String> },
    /// List matches in `svc` for a song shown in the app (Home's hearts, and the open list's other
    /// services): `from` is the service it was listed or played in.
    LikeSong { svc: Svc, from: Svc, title: String, artist: String, q: Option<String> },
    /// Like match `idx` of like list `id`.
    LikePick { id: u32, idx: u32 },
    LikeClose,
    Mini(bool),
    /// From the mini player: bring the main window back.
    Expand,
    /// From the mini player: start a window drag.
    Drag,
    /// Where this player leaves room for the service's own Skip button (physical pixels).
    SkipRoom(Option<Rect>),
    /// The pointer comes to Skip ad in a player.
    SkipReach,
    /// Open or close the queue panel.
    QueuePanel(bool),
    LyricsPanel(bool),
    /// Move the song to line `i` of the lyrics on show (version `v` of them).
    LyricJump { v: u32, i: usize },
    /// Add result `idx` of search `id` of `svc` to the queue (the link comes from our side).
    QueueAdd { svc: Svc, id: u32, idx: u32 },
    /// Add the song now playing to the queue.
    QueueAddPlaying,
    /// Play this queued song now.
    QueuePlay(u32),
    QueueRemove(u32),
    /// Move a queued song to position `to`.
    QueueMove { id: u32, to: usize },
    QueueShuffle,
    QueueClear,
    /// Put back the songs a mix took the place of.
    QueueRestore,
    /// Open "Play on..." for this song.
    PlayOn(SongRef),
    /// Look for the open list's song in this service.
    PlayOnIn(Svc),
    /// Play match `n` of the open list.
    PlayOnPick(usize),
    /// Open the look-alikes the dock's note offers.
    PlayOnShow,
    PlayOnClose,
    /// Not the match that plays now: go on with the next song.
    PlayOnUndo,
    /// Make a mix and open it.
    MixNew { name: String, from: MixFrom },
    /// Show this mix as a list, or none.
    MixOpen(Option<u32>),
    MixRename { id: u32, name: String },
    MixDelete(u32),
    /// Its songs take the queue's place and start: all, or from `song` on, or shuffled.
    MixPlay { id: u32, song: Option<u32>, shuffle: bool },
    /// Its songs go to the end of the queue.
    MixQueue(u32),
    MixRemove { id: u32, song: u32 },
    MixMove { id: u32, song: u32, to: usize },
    /// Add the song playing to this mix.
    MixAddPlaying(u32),
    /// From now on every + adds to this mix; `None`: to the queue again.
    MixAdding(Option<u32>),
    /// Open or close the "Add to a mix" list.
    MixPick(bool),
    /// Make a mix from the album or playlist page behind that list.
    MixFromPage,
    /// Stop reading that page; nothing is kept.
    MixReadStop,
    MixExport(u32),
    MixImport,
    /// Set the sleep timer.
    Sleep(SleepSet),
    /// The release JSON the frame fetched (it may be an error body).
    UpdateResult(String),
    OpenUpdate,
    Quit,
}

/// Where a new mix gets its songs.
/// A song on show in the window, named by what the window knows about it (never by its link,
/// except in the history, whose entries have no other name).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SongRef {
    Playing,
    Hit { svc: Svc, id: u32, idx: u32 },
    Queue(u32),
    Mix { id: u32, song: u32 },
    Recent { svc: Svc, link: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MixFrom {
    Nothing,
    Queue,
    Playing,
}

/// A button's place: no bigger than a button is, and on a screen.
fn parse_rect(v: &Value) -> Option<Rect> {
    let n = |k: &str, lo: f64, hi: f64| v.get(k)?.as_f64().filter(|x| (lo..=hi).contains(x)).map(f64::round);
    Some(Rect { x: n("x", 0.0, 20_000.0)? as i32, y: n("y", 0.0, 20_000.0)? as i32, w: n("w", 8.0, 900.0)? as u32, h: n("h", 8.0, 300.0)? as u32 })
}

pub fn parse_frame(body: &str) -> Option<FrameCmd> {
    let v: Value = serde_json::from_str(body).ok()?;
    let num = |k: &str| count(v.get(k)?);
    let svc = || v.get("svc").and_then(Value::as_str).and_then(Svc::from_key);
    Some(match v.get("cmd")?.as_str()? {
        "ready" => FrameCmd::Ready,
        "show" => FrameCmd::Show(svc()?),
        "play" => FrameCmd::Play(svc()),
        "pause" => FrameCmd::Pause(svc()),
        "toggle" => FrameCmd::Toggle(svc()),
        "next" => FrameCmd::Next(svc()),
        "previous" => FrameCmd::Previous(svc()),
        "mute" => FrameCmd::Mute(svc()?),
        "volume" => FrameCmd::Volume { svc: svc()?, v: v.get("v")?.as_f64().filter(|x| x.is_finite())?.clamp(0.0, crate::settings::MAX_VOLUME) },
        "home" => FrameCmd::Home(svc()?),
        "service" => FrameCmd::Service { svc: svc()?, on: v.get("on")?.as_bool()? },
        "setting" => FrameCmd::Setting { name: v.get("name")?.as_str()?.to_string(), value: v.get("value")?.as_bool()? },
        "settings" => FrameCmd::SettingsPanel(v.get("open")?.as_bool()?),
        "homePanel" | "searchPanel" => FrameCmd::HomePanel(v.get("open")?.as_bool()?),
        "skipAd" => FrameCmd::SkipAd(svc()),
        "seek" => FrameCmd::Seek(v.get("t")?.as_f64().filter(|t| t.is_finite() && *t >= 0.0)?),
        "replay" => {
            let s = svc()?;
            FrameCmd::Replay { svc: s, link: track_link(s, v.get("link")?.as_str()?)? }
        }
        "openPick" => FrameCmd::OpenPick {
            svc: svc()?,
            id: u32::try_from(v.get("id")?.as_u64()?).ok()?,
            idx: u32::try_from(v.get("idx")?.as_u64()?).ok()?,
        },
        "clearHistory" => FrameCmd::ClearHistory,
        "search" => FrameCmd::Search(search::clean_query(v.get("q")?.as_str()?)?),
        "searchNow" => FrameCmd::SearchNow(search::clean_query(v.get("q")?.as_str()?)?),
        "pick" => FrameCmd::Pick {
            svc: svc()?,
            id: u32::try_from(v.get("id")?.as_u64()?).ok()?,
            idx: u32::try_from(v.get("idx")?.as_u64()?).ok()?,
        },
        "like" => FrameCmd::Like { svc: svc()?, q: v.get("q").and_then(Value::as_str).and_then(search::clean_query) },
        "likeSong" => FrameCmd::LikeSong {
            svc: svc()?,
            from: Svc::from_key(v.get("from")?.as_str()?)?,
            title: Some(text(v.get("title")?)).filter(|t| !t.is_empty())?,
            artist: text(&v["artist"]),
            q: v.get("q").and_then(Value::as_str).and_then(search::clean_query),
        },
        "likePick" => FrameCmd::LikePick { id: u32::try_from(v.get("id")?.as_u64()?).ok()?, idx: u32::try_from(v.get("idx")?.as_u64()?).ok()? },
        "likeClose" => FrameCmd::LikeClose,
        "mini" => FrameCmd::Mini(v.get("open")?.as_bool()?),
        "expand" => FrameCmd::Expand,
        "drag" => FrameCmd::Drag,
        "skipReach" => FrameCmd::SkipReach,
        "skipRoom" => FrameCmd::SkipRoom(match v.get("at")? {
            Value::Null => None,
            r => Some(parse_rect(r)?),
        }),
        "queuePanel" => FrameCmd::QueuePanel(v.get("open")?.as_bool()?),
        "lyricsPanel" => FrameCmd::LyricsPanel(v.get("open")?.as_bool()?),
        "lyricJump" => FrameCmd::LyricJump { v: u32::try_from(v.get("v")?.as_u64()?).ok()?, i: usize::try_from(v.get("i")?.as_u64()?).ok()? },
        "queueAdd" => FrameCmd::QueueAdd {
            svc: svc()?,
            id: u32::try_from(v.get("id")?.as_u64()?).ok()?,
            idx: u32::try_from(v.get("idx")?.as_u64()?).ok()?,
        },
        "queueAddPlaying" => FrameCmd::QueueAddPlaying,
        "queuePlay" => FrameCmd::QueuePlay(u32::try_from(v.get("id")?.as_u64()?).ok()?),
        "queueRemove" => FrameCmd::QueueRemove(u32::try_from(v.get("id")?.as_u64()?).ok()?),
        "queueMove" => FrameCmd::QueueMove { id: u32::try_from(v.get("id")?.as_u64()?).ok()?, to: usize::try_from(v.get("to")?.as_u64()?).ok()? },
        "queueShuffle" => FrameCmd::QueueShuffle,
        "queueClear" => FrameCmd::QueueClear,
        "queueRestore" => FrameCmd::QueueRestore,
        "playOn" => FrameCmd::PlayOn(match v.get("from")?.as_str()? {
            "playing" => SongRef::Playing,
            "search" => SongRef::Hit { svc: svc()?, id: num("id")?, idx: num("idx")? },
            "queue" => SongRef::Queue(num("id")?),
            "mix" => SongRef::Mix { id: num("id")?, song: num("song")? },
            "recent" => {
                let svc = svc()?;
                SongRef::Recent { svc, link: track_link(svc, v.get("link")?.as_str()?)? }
            }
            _ => return None,
        }),
        "playOnIn" => FrameCmd::PlayOnIn(svc()?),
        "playOnPick" => FrameCmd::PlayOnPick(num("n")? as usize),
        "playOnShow" => FrameCmd::PlayOnShow,
        "playOnClose" => FrameCmd::PlayOnClose,
        "playOnUndo" => FrameCmd::PlayOnUndo,
        "mixNew" => FrameCmd::MixNew {
            name: v.get("name").and_then(Value::as_str).and_then(mixes::clean_name).unwrap_or_default(),
            from: match v.get("from").and_then(Value::as_str) {
                Some("queue") => MixFrom::Queue,
                Some("playing") => MixFrom::Playing,
                _ => MixFrom::Nothing,
            },
        },
        "mixOpen" => FrameCmd::MixOpen(num("id")),
        "mixRename" => FrameCmd::MixRename { id: num("id")?, name: mixes::clean_name(v.get("name")?.as_str()?)? },
        "mixDelete" => FrameCmd::MixDelete(num("id")?),
        "mixPlay" => FrameCmd::MixPlay { id: num("id")?, song: num("song"), shuffle: v.get("shuffle").and_then(Value::as_bool).unwrap_or(false) },
        "mixQueue" => FrameCmd::MixQueue(num("id")?),
        "mixRemove" => FrameCmd::MixRemove { id: num("id")?, song: num("song")? },
        "mixMove" => FrameCmd::MixMove { id: num("id")?, song: num("song")?, to: num("to")? as usize },
        "mixAddPlaying" => FrameCmd::MixAddPlaying(num("id")?),
        "mixAdding" => FrameCmd::MixAdding(num("id")),
        "mixPick" => FrameCmd::MixPick(v.get("open")?.as_bool()?),
        "mixFromPage" => FrameCmd::MixFromPage,
        "mixReadStop" => FrameCmd::MixReadStop,
        "mixExport" => FrameCmd::MixExport(num("id")?),
        "mixImport" => FrameCmd::MixImport,
        "sleep" => FrameCmd::Sleep(if v.get("end").and_then(Value::as_bool) == Some(true) {
            SleepSet::EndOfSong
        } else {
            match v.get("mins")?.as_u64()? {
                0 => SleepSet::Off,
                m @ 1..=600 => SleepSet::Mins(m as u32),
                _ => return None,
            }
        }),
        "updateResult" => FrameCmd::UpdateResult(v.get("body")?.as_str()?.chars().take(256 * 1024).collect()),
        "openUpdate" => FrameCmd::OpenUpdate,
        "quit" => FrameCmd::Quit,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_popups_only_from_the_sign_in_frame() {
        let sc = ServiceConfig::real(Svc::SoundCloud);
        assert!(blank_popup_ok("about:blank", "https://secure.soundcloud.com/web-auth?x=1", &sc));
        assert!(!blank_popup_ok("about:blank", "https://gum.criteo.com/syncframe", &sc), "an ad frame");
        assert!(!blank_popup_ok("about:blank", "http://secure.soundcloud.com/", &sc), "not https");
        assert!(!blank_popup_ok("about:blank", "about:srcdoc", &sc));
        assert!(!blank_popup_ok("about:blank", "", &sc), "unknown opener");
        assert!(!blank_popup_ok("https://ads.example/", "https://secure.soundcloud.com/", &sc), "not empty");
        assert!(!blank_popup_ok("about:blank", "https://accounts.google.com/", &ServiceConfig::real(Svc::Ytm)), "only SoundCloud needs it");
    }

    #[test]
    fn whole_pages_of_songs_are_parsed_and_bounded() {
        let p = |body: &str| parse_page(body).map(|m| m.1);
        assert_eq!(p(r#"{"svc":"ytm","type":"listPage","data":null}"#), Some(PageMsg::ListPage(None)));
        assert_eq!(p(r#"{"svc":"ytm","type":"listPage","data":{"title":" Hits ","total":182}}"#), Some(PageMsg::ListPage(Some(("Hits".into(), Some(182))))));
        assert_eq!(p(r#"{"svc":"ytm","type":"pageProgress","data":{"id":3,"count":40}}"#), Some(PageMsg::PageProgress { id: 3, count: 40 }));
        let song = |i: usize| format!(r#"{{"link":"/track/song{i:05}?si=1","title":"T{i}","artist":"A","art":"https://i.example/a.jpg"}}"#);
        let bad = r#"{"link":"https://evil.example/","title":"x"},{"link":"/track/song99999","title":""}"#;
        let body = format!(r#"{{"svc":"spotify","type":"pageSongs","data":{{"id":3,"title":"Hits","total":250,"songs":[{bad},{}]}}}}"#, (0..250).map(song).collect::<Vec<_>>().join(","));
        let Some(PageMsg::PageSongs { id: 3, songs }) = p(&body) else { panic!("not read") };
        assert_eq!((songs.songs.len(), songs.songs[0].link.as_str(), songs.total, songs.cut), (mixes::MAX_SONGS, "/track/song00000", Some(250), false));
    }

    #[test]
    fn mix_commands_are_parsed() {
        let f = |b: &str| parse_frame(b);
        assert_eq!(f(r#"{"cmd":"mixNew","name":"  A  b ","from":"queue"}"#), Some(FrameCmd::MixNew { name: "A b".into(), from: MixFrom::Queue }));
        assert_eq!(f(r#"{"cmd":"playOn","from":"search","svc":"ytm","id":3,"idx":1}"#), Some(FrameCmd::PlayOn(SongRef::Hit { svc: Svc::Ytm, id: 3, idx: 1 })));
        assert_eq!(f(r#"{"cmd":"playOn","from":"recent","svc":"ytm","link":"https://evil.example/"}"#), None, "only a song's own link");
        assert_eq!(f(r#"{"cmd":"playOn","from":"elsewhere"}"#), None);
        assert_eq!(f(r#"{"cmd":"playOnIn","svc":"spotify"}"#), Some(FrameCmd::PlayOnIn(Svc::Spotify)));
        assert_eq!(f(r#"{"cmd":"playOnPick","n":2}"#), Some(FrameCmd::PlayOnPick(2)));
        assert_eq!(f(r#"{"cmd":"mixNew"}"#), Some(FrameCmd::MixNew { name: String::new(), from: MixFrom::Nothing }));
        assert_eq!(f(r#"{"cmd":"mixOpen","id":null}"#), Some(FrameCmd::MixOpen(None)));
        assert_eq!(f(r#"{"cmd":"mixPlay","id":4,"shuffle":true}"#), Some(FrameCmd::MixPlay { id: 4, song: None, shuffle: true }));
        assert_eq!(f(r#"{"cmd":"mixMove","id":4,"song":9,"to":2}"#), Some(FrameCmd::MixMove { id: 4, song: 9, to: 2 }));
        assert_eq!(f(r#"{"cmd":"mixRename","id":4,"name":" "}"#), None);
        assert_eq!(f(r#"{"cmd":"mixDelete"}"#), None);
        assert_eq!(f(r#"{"cmd":"mixAdding"}"#), Some(FrameCmd::MixAdding(None)));
    }

    #[test]
    fn lyrics_are_parsed_and_bounded() {
        let p = |data: &str| parse_page(&format!(r#"{{"svc":"spotify","type":"lyrics","data":{data}}}"#)).map(|m| m.1);
        let Some(PageMsg::Lyrics { title, found: lyrics::Found::Lines { lines, credit, jump }, .. }) =
            p(r#"{"title":" S ","artist":"A","state":"lines","credit":"C","jump":true,"lines":[{"text":" a ","start":1.5},{"text":""},{"start":-1,"text":"<b>b</b>"}]}"#)
        else {
            panic!("not read")
        };
        assert_eq!((title.as_str(), credit.as_str(), jump), ("S", "C", true));
        assert_eq!(lines.iter().map(|l| (l.text.as_str(), l.start)).collect::<Vec<_>>(), [("a", Some(1.5)), ("", None), ("<b>b</b>", None)]);
        assert_eq!(p(r#"{"title":"S","artist":"A","state":"none"}"#), Some(PageMsg::Lyrics { title: "S".into(), artist: "A".into(), found: lyrics::Found::None }));
        assert_eq!(p(r#"{"title":"S","state":"lines","lines":[{"text":" "}]}"#), None, "blank lines only");
        assert_eq!(p(r#"{"title":"S","state":"other"}"#), None);
        let many = format!(r#"{{"title":"S","state":"lines","lines":[{}]}}"#, vec![format!(r#"{{"text":"{}"}}"#, "x".repeat(900)); 700].join(","));
        let Some(PageMsg::Lyrics { found: lyrics::Found::Lines { lines, .. }, .. }) = p(&many) else { panic!("not read") };
        assert_eq!((lines.len(), lines[0].text.len()), (lyrics::MAX_LINES, lyrics::MAX_LINE_CHARS));
    }

    fn ytm() -> ServiceConfig {
        ServiceConfig::real(Svc::Ytm)
    }

    #[test]
    fn origin_checks() {
        let c = ytm();
        assert!(service_source_ok("https://music.youtube.com/watch?v=x", &c));
        assert!(service_source_ok("https://MUSIC.youtube.com:443/", &c));
        assert!(!service_source_ok("http://music.youtube.com/", &c), "plain http refused");
        assert!(!service_source_ok("https://googleads.g.doubleclick.net/pagead", &c), "ad frame refused");
        assert!(!service_source_ok("https://music.youtube.com.evil.example/", &c));
        assert!(!service_source_ok("https://evil.example/?https://music.youtube.com/", &c));
        assert!(!service_source_ok("https://user@evil.example/", &c));
        assert!(!service_source_ok("https://music.youtube.com@evil.example/", &c));
        assert!(!service_source_ok("about:blank", &c));
        assert!(!service_source_ok("", &c));
        let sp = ServiceConfig::real(Svc::Spotify);
        assert!(!service_source_ok("https://music.youtube.com/", &sp), "other service refused");
    }

    #[test]
    fn fixture_origin_is_http_localhost_only() {
        let f = ServiceConfig::fixture(Svc::Spotify);
        assert!(service_source_ok("http://fixture.localhost/service.html?svc=spotify", &f));
        assert!(!service_source_ok("http://duetport.localhost/index.html", &f));
        assert!(!service_source_ok("https://open.spotify.com/", &f));
    }

    #[test]
    fn frame_origin() {
        assert!(frame_source_ok("http://duetport.localhost/index.html"));
        assert!(frame_source_ok("http://duetport.localhost/mini.html"));
        assert!(!frame_source_ok("https://duetport.localhost/"));
        assert!(!frame_source_ok("http://fixture.localhost/"));
        assert!(!frame_source_ok("https://open.spotify.com/"));
    }

    #[test]
    fn popups_only_to_sign_in_hosts() {
        let c = ytm();
        assert!(popup_ok("https://accounts.google.com/ServiceLogin?x", &c));
        assert!(!popup_ok("http://accounts.google.com/", &c));
        assert!(!popup_ok("https://ads.example/", &c));
        assert!(!popup_ok("https://accounts.spotify.com/", &c));
    }

    #[test]
    fn parses_meta_and_picks_artwork() {
        let body = r#"{"svc":"spotify","type":"meta","data":{"title":"  Song ","artist":"A","album":"B",
            "artwork":[{"src":"https://i.scdn.co/64","sizes":"64x64"},{"src":"https://i.scdn.co/300","sizes":"300x300"},
                       {"src":"https://i.scdn.co/640","sizes":"640x640"},{"src":"javascript:alert(1)","sizes":"300x300"}]}}"#;
        let (svc, m) = parse_page(body).unwrap();
        assert_eq!(svc, Svc::Spotify);
        assert_eq!(
            m,
            PageMsg::Meta(Some(Track {
                title: "Song".into(),
                artist: "A".into(),
                album: "B".into(),
                artwork: Some("https://i.scdn.co/300".into()),
                link: None,
            }))
        );
    }

    #[test]
    fn artwork_without_sizes_and_bad_schemes() {
        let body = r#"{"svc":"ytm","type":"meta","data":{"title":"T","artist":"","artwork":[
            {"src":"data:image/png;base64,AAAA"},{"src":"http://evil.example/x.jpg"},{"src":"https://i.ytimg.com/x.jpg","sizes":"undefinedxundefined"}]}}"#;
        let (_, m) = parse_page(body).unwrap();
        let PageMsg::Meta(Some(t)) = m else { panic!() };
        assert_eq!(t.artwork.as_deref(), Some("https://i.ytimg.com/x.jpg"));
    }

    #[test]
    fn empty_meta_is_none_and_long_text_is_cut() {
        let (_, m) = parse_page(r#"{"svc":"ytm","type":"meta","data":{"title":"","artist":""}}"#).unwrap();
        assert_eq!(m, PageMsg::Meta(None));
        let long = "x".repeat(5000);
        let (_, m) = parse_page(&format!(r#"{{"svc":"ytm","type":"meta","data":{{"title":"{long}"}}}}"#)).unwrap();
        let PageMsg::Meta(Some(t)) = m else { panic!() };
        assert_eq!(t.title.chars().count(), 300);
    }

    #[test]
    fn parses_playback_and_rejects_junk() {
        let (_, m) = parse_page(r#"{"svc":"ytm","type":"playback","data":{"playing":true,"t":12.5,"d":null}}"#).unwrap();
        assert_eq!(m, PageMsg::Playback { playing: true, t: Some(12.5), d: None });
        let (_, m) = parse_page(r#"{"svc":"ytm","type":"playback","data":{"playing":false,"t":-1,"d":"NaN"}}"#).unwrap();
        assert_eq!(m, PageMsg::Playback { playing: false, t: None, d: None });
        assert!(parse_page(r#"{"svc":"ytm","type":"playback","data":{}}"#).is_none());
        assert!(parse_page(r#"{"svc":"other","type":"ready"}"#).is_none());
        assert!(parse_page(r#"{"svc":"ytm","type":"nope"}"#).is_none());
        assert!(parse_page("not json").is_none());
    }

    #[test]
    fn parses_frame_commands() {
        assert_eq!(parse_frame(r#"{"cmd":"show","svc":"spotify"}"#), Some(FrameCmd::Show(Svc::Spotify)));
        assert_eq!(parse_frame(r#"{"cmd":"toggle"}"#), Some(FrameCmd::Toggle(None)));
        assert_eq!(
            parse_frame(r#"{"cmd":"setting","name":"adMute","value":true}"#),
            Some(FrameCmd::Setting { name: "adMute".into(), value: true })
        );
        assert_eq!(parse_frame(r#"{"cmd":"mini","open":true}"#), Some(FrameCmd::Mini(true)));
        assert_eq!(parse_frame(r#"{"cmd":"show"}"#), None);
        assert_eq!(parse_frame(r#"{"cmd":"rm -rf"}"#), None);
    }

    #[test]
    fn parses_search_results() {
        let body = r#"{"svc":"spotify","type":"results","data":{"id":4,"items":[
            {"kind":"song","title":" Hope ","subtitle":"XXXTENTACION","art":"https://i.scdn.co/image/x","explicit":true,"idx":0},
            {"kind":"Single","title":"Moonlight","subtitle":"","art":"javascript:alert(1)","idx":1},
            {"kind":"artist","title":"","idx":2},
            {"kind":"album","title":"No idx"},
            {"kind":"album","title":"Huge idx","idx":99999},
            {"kind":"weird","title":"Thing","idx":5}]}}"#;
        let (svc, m) = parse_page(body).unwrap();
        assert_eq!(svc, Svc::Spotify);
        let PageMsg::Results { id, outcome: Ok(h), done: true } = m else { panic!("{m:?}") };
        assert_eq!(id, 4);
        assert_eq!(h.len(), 3, "untitled, idx-less and out-of-range items are dropped");
        assert_eq!(h[0], Hit { kind: Kind::Song, title: "Hope".into(), subtitle: "XXXTENTACION".into(), art: Some("https://i.scdn.co/image/x".into()), explicit: true, link: None, paid: false, idx: 0 });
        assert!(!h[1].explicit, "explicit defaults to false");
        assert_eq!((h[1].kind, h[1].art.as_deref()), (Kind::Album, None), "script URL refused as artwork");
        assert_eq!(h[2].kind, Kind::Other);
    }

    #[test]
    fn parses_search_errors_and_caps_results() {
        let (_, m) = parse_page(r#"{"svc":"ytm","type":"results","data":{"id":1,"error":"Search box not found"}}"#).unwrap();
        assert_eq!(m, PageMsg::Results { id: 1, outcome: Err("Search box not found".into()), done: true });
        let (_, m) = parse_page(r#"{"svc":"ytm","type":"results","data":{"id":1,"error":""}}"#).unwrap();
        assert_eq!(m, PageMsg::Results { id: 1, outcome: Err("Search failed".into()), done: true });
        let (_, m) = parse_page(r#"{"svc":"ytm","type":"results","data":{"id":1,"done":false,"error":"x"}}"#).unwrap();
        assert!(matches!(m, PageMsg::Results { done: true, .. }), "an error is final");
        let (_, m) = parse_page(r#"{"svc":"ytm","type":"results","data":{"id":1,"done":false,"items":[{"title":"a","idx":0}]}}"#).unwrap();
        assert!(matches!(m, PageMsg::Results { done: false, outcome: Ok(ref h), .. } if h.len() == 1), "results so far");
        let items: Vec<String> = (0..60).map(|i| format!(r#"{{"kind":"song","title":"t{i}","idx":{i}}}"#)).collect();
        let (_, m) = parse_page(&format!(r#"{{"svc":"ytm","type":"results","data":{{"id":2,"items":[{}]}}}}"#, items.join(","))).unwrap();
        let PageMsg::Results { outcome: Ok(h), .. } = m else { panic!() };
        assert_eq!(h.len(), search::MAX_HITS);
        assert!(parse_page(r#"{"svc":"ytm","type":"results","data":{"items":[]}}"#).is_none(), "no id");
        assert!(parse_page(r#"{"svc":"ytm","type":"results","data":{"id":-1,"items":[]}}"#).is_none());
        assert_eq!(parse_page(r#"{"svc":"ytm","type":"key","data":{"name":"search"}}"#).map(|x| x.1), Some(PageMsg::SearchKey));
        assert!(parse_page(r#"{"svc":"ytm","type":"key","data":{"name":"other"}}"#).is_none());
    }

    #[test]
    fn parses_search_commands() {
        assert_eq!(parse_frame(r#"{"cmd":"search","q":"  hope   x "}"#), Some(FrameCmd::Search("hope x".into())));
        assert_eq!(parse_frame(r#"{"cmd":"searchNow","q":"hope"}"#), Some(FrameCmd::SearchNow("hope".into())));
        assert_eq!(parse_frame(r#"{"cmd":"searchNow","q":"  "}"#), None);
        assert_eq!(parse_frame(r#"{"cmd":"search","q":"   "}"#), None, "empty query refused");
        assert_eq!(parse_frame(r#"{"cmd":"searchPanel","open":true}"#), Some(FrameCmd::HomePanel(true)));
        assert_eq!(parse_frame(r#"{"cmd":"homePanel","open":false}"#), Some(FrameCmd::HomePanel(false)));
        assert_eq!(parse_frame(r#"{"cmd":"pick","svc":"ytm","id":3,"idx":7}"#), Some(FrameCmd::Pick { svc: Svc::Ytm, id: 3, idx: 7 }));
        assert_eq!(parse_frame(r#"{"cmd":"pick","svc":"ytm","id":3}"#), None);
        assert_eq!(parse_frame(r#"{"cmd":"pick","svc":"x","id":3,"idx":1}"#), None);
    }

    #[test]
    fn track_links_only_in_the_services_own_shapes() {
        assert_eq!(track_link(Svc::Ytm, "watch?v=dQw4w9WgXcQ").as_deref(), Some("watch?v=dQw4w9WgXcQ"));
        assert_eq!(track_link(Svc::Ytm, "watch?v=a_b-c1"), Some("watch?v=a_b-c1".into()));
        assert_eq!(track_link(Svc::Spotify, "/track/4uLU6hMCjMI75M1A2tKUQC").as_deref(), Some("/track/4uLU6hMCjMI75M1A2tKUQC"));
        assert!(track_link(Svc::Spotify, "/episode/0Q86acNRm6V9GYx55SXKwf").is_some());
        for bad in ["https://evil.example/watch?v=abcdefg", "watch?v=abc", "watch?v=abcdefg&next=//evil", "watch?v=abc/../../x", "/watch?v=abcdefg", "javascript:alert(1)", ""] {
            assert_eq!(track_link(Svc::Ytm, bad), None, "{bad}");
        }
        for bad in ["/track/abc_def12", "/track/abc", "/album/4uLU6hMCjMI75M1A2tKUQC", "//evil.example/track/abcdefg", "/track/abcdefg?x=1", "watch?v=dQw4w9WgXcQ"] {
            assert_eq!(track_link(Svc::Spotify, bad), None, "{bad}");
        }
    }

    #[test]
    fn meta_carries_a_checked_link() {
        let (_, m) = parse_page(r#"{"svc":"spotify","type":"meta","data":{"title":"T","artist":"A","link":"/track/abcdef123"}}"#).unwrap();
        let PageMsg::Meta(Some(t)) = m else { panic!() };
        assert_eq!(t.link.as_deref(), Some("/track/abcdef123"));
        let (_, m) = parse_page(r#"{"svc":"spotify","type":"meta","data":{"title":"T","link":"https://evil.example/"}}"#).unwrap();
        let PageMsg::Meta(Some(t)) = m else { panic!() };
        assert_eq!(t.link, None);
    }

    #[test]
    fn parses_skippable_ads_and_picks() {
        assert_eq!(parse_page(r#"{"svc":"ytm","type":"adskip","data":{"skippable":true}}"#).map(|x| x.1), Some(PageMsg::AdSkippable(true)));
        assert!(parse_page(r#"{"svc":"ytm","type":"adskip","data":{}}"#).is_none());
        let at = Rect { x: 691, y: 429, w: 85, h: 36 };
        assert_eq!(parse_page(r#"{"svc":"ytm","type":"skipspot","data":{"x":690.6,"y":429.3,"w":85.2,"h":36}}"#).map(|x| x.1), Some(PageMsg::SkipSpot(Some(at))));
        assert_eq!(parse_page(r#"{"svc":"ytm","type":"skipspot","data":null}"#).map(|x| x.1), Some(PageMsg::SkipSpot(None)));
        assert_eq!(parse_page(r#"{"svc":"ytm","type":"skiplabel","data":{"text":"Skip ads and much more than fits"}}"#).map(|x| x.1), Some(PageMsg::SkipLabel("Skip ads and much more t".into())));
        assert!(parse_page(r#"{"svc":"ytm","type":"skiplabel","data":{}}"#).is_none());
        assert_eq!(parse_page(r#"{"svc":"ytm","type":"skipready","data":{}}"#).map(|x| x.1), Some(PageMsg::SkipReady));
        // The whole page, a sliver or a place off the page is no button.
        for bad in [r#"{"x":0,"y":0,"w":1208,"h":712}"#, r#"{"x":5,"y":5,"w":85,"h":2}"#, r#"{"x":-40,"y":5,"w":85,"h":36}"#, "{}", "7"] {
            assert!(parse_page(&format!(r#"{{"svc":"ytm","type":"skipspot","data":{bad}}}"#)).is_none(), "{bad}");
        }
        assert_eq!(parse_frame(r#"{"cmd":"skipRoom","at":{"x":691,"y":429,"w":85,"h":36}}"#), Some(FrameCmd::SkipRoom(Some(at))));
        assert_eq!(parse_frame(r#"{"cmd":"skipRoom","at":null}"#), Some(FrameCmd::SkipRoom(None)));
        assert_eq!(parse_frame(r#"{"cmd":"skipRoom"}"#), None);
        assert_eq!(parse_frame(r#"{"cmd":"skipReach"}"#), Some(FrameCmd::SkipReach));
    }

    #[test]
    fn song_links_are_cut_to_the_track_and_checked() {
        assert_eq!(song_link(Svc::Ytm, "watch?v=abcdefghijk&list=RDAMVM"), Some("watch?v=abcdefghijk".into()));
        assert_eq!(song_link(Svc::Ytm, "https://music.youtube.com/watch?v=abcdefghijk"), Some("watch?v=abcdefghijk".into()));
        assert_eq!(song_link(Svc::Spotify, "/track/4uLU6hMCjMI75M1A2tKUQC?si=x"), Some("/track/4uLU6hMCjMI75M1A2tKUQC".into()));
        assert_eq!(song_link(Svc::Spotify, "https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC"), Some("/track/4uLU6hMCjMI75M1A2tKUQC".into()));
        assert_eq!(song_link(Svc::Spotify, "/album/4uLU6hMCjMI75M1A2tKUQC"), None, "albums are not songs");
        assert_eq!(song_link(Svc::Ytm, "browse/MPREb_x"), None);
        assert_eq!(song_link(Svc::Ytm, "https://evil.example/watch?v=abcdefghijk"), None);
        assert_eq!(song_link(Svc::Spotify, "watch?v=abcdefghijk"), None, "the other service's link");
        assert_eq!(song_link(Svc::Ytm, "watch?v=a b"), None);
    }

    #[test]
    fn hits_carry_song_links_and_pages_add_songs() {
        let body = r#"{"svc":"ytm","type":"results","data":{"id":1,"items":[
            {"kind":"song","title":"A","idx":0,"link":"watch?v=abcdefghijk&list=x"},
            {"kind":"album","title":"B","idx":1,"link":"browse/MPREb_1"},
            {"kind":"song","title":"C","idx":2}]}}"#;
        let Some((_, PageMsg::Results { outcome: Ok(h), .. })) = parse_page(body) else { panic!() };
        assert_eq!(h.iter().map(|h| h.link.as_deref()).collect::<Vec<_>>(), [Some("watch?v=abcdefghijk"), None, None]);
        let p = |b: &str| parse_page(b).map(|x| x.1);
        assert_eq!(
            p(r#"{"svc":"spotify","type":"queueAdd","data":{"link":"/track/4uLU6hMCjMI75M1A2tKUQC","title":" Song ","artist":"Who","art":"https://i.scdn.co/a"}}"#),
            Some(PageMsg::QueueAdd { link: "/track/4uLU6hMCjMI75M1A2tKUQC".into(), title: "Song".into(), artist: "Who".into(), art: Some("https://i.scdn.co/a".into()) })
        );
        assert!(p(r#"{"svc":"spotify","type":"queueAdd","data":{"link":"/playlist/4uLU6hMCjMI75M1A2tKUQC","title":"x"}}"#).is_none());
        assert!(p(r#"{"svc":"spotify","type":"queueAdd","data":{"link":"/track/4uLU6hMCjMI75M1A2tKUQC","title":""}}"#).is_none());
        assert!(p(r#"{"svc":"ytm","type":"queueAdd","data":{"title":"x"}}"#).is_none());
    }

    #[test]
    fn parses_queue_and_sleep_commands() {
        let f = parse_frame;
        assert_eq!(f(r#"{"cmd":"queuePanel","open":true}"#), Some(FrameCmd::QueuePanel(true)));
        assert_eq!(f(r#"{"cmd":"lyricsPanel","open":true}"#), Some(FrameCmd::LyricsPanel(true)));
        assert_eq!(f(r#"{"cmd":"lyricJump","v":3,"i":7}"#), Some(FrameCmd::LyricJump { v: 3, i: 7 }));
        assert_eq!(f(r#"{"cmd":"lyricJump","v":3,"i":-1}"#), None);
        assert_eq!(f(r#"{"cmd":"queueAdd","svc":"ytm","id":3,"idx":1}"#), Some(FrameCmd::QueueAdd { svc: Svc::Ytm, id: 3, idx: 1 }));
        assert_eq!(f(r#"{"cmd":"queueAdd","id":3,"idx":1}"#), None);
        assert_eq!(f(r#"{"cmd":"queueAddPlaying"}"#), Some(FrameCmd::QueueAddPlaying));
        assert_eq!(f(r#"{"cmd":"queuePlay","id":7}"#), Some(FrameCmd::QueuePlay(7)));
        assert_eq!(f(r#"{"cmd":"queueRemove","id":-1}"#), None);
        assert_eq!(f(r#"{"cmd":"queueMove","id":7,"to":0}"#), Some(FrameCmd::QueueMove { id: 7, to: 0 }));
        assert_eq!(f(r#"{"cmd":"queueShuffle"}"#), Some(FrameCmd::QueueShuffle));
        assert_eq!(f(r#"{"cmd":"queueClear"}"#), Some(FrameCmd::QueueClear));
        assert_eq!(f(r#"{"cmd":"sleep","mins":30}"#), Some(FrameCmd::Sleep(SleepSet::Mins(30))));
        assert_eq!(f(r#"{"cmd":"sleep","mins":0}"#), Some(FrameCmd::Sleep(SleepSet::Off)));
        assert_eq!(f(r#"{"cmd":"sleep","end":true}"#), Some(FrameCmd::Sleep(SleepSet::EndOfSong)));
        assert_eq!(f(r#"{"cmd":"sleep","mins":100000}"#), None);
        assert_eq!(f(r#"{"cmd":"sleep"}"#), None);
    }

    #[test]
    fn parses_song_ends() {
        let p = |b: &str| parse_page(b).map(|x| x.1);
        assert_eq!(p(r#"{"svc":"spotify","type":"ended","data":{"held":true,"left":0.14}}"#), Some(PageMsg::Ended { held: true, left: Some(0.14), forced: false }));
        assert_eq!(p(r#"{"svc":"ytm","type":"ended","data":{"held":false}}"#), Some(PageMsg::Ended { held: false, left: None, forced: false }));
        assert_eq!(p(r#"{"svc":"ytm","type":"ended","data":{"held":true,"left":-3}}"#), Some(PageMsg::Ended { held: true, left: None, forced: false }), "a bad number is dropped");
        assert_eq!(p(r#"{"svc":"spotify","type":"ended","data":{"held":true,"left":0.5,"forced":true}}"#), Some(PageMsg::Ended { held: true, left: Some(0.5), forced: true }));
        assert!(p(r#"{"svc":"ytm","type":"ended","data":{}}"#).is_none());
        let items: Vec<String> = (0..30).map(|i| format!(r#"{{"kind":"album","title":"p{i}","subtitle":"s","art":"https://x/{i}","idx":{i}}}"#)).collect();
        let (_, m) = parse_page(&format!(r#"{{"svc":"spotify","type":"picks","data":{{"v":2,"items":[{},{{"title":"","idx":99}}]}}}}"#, items.join(","))).unwrap();
        let PageMsg::Picks { v, items } = m else { panic!("{m:?}") };
        assert_eq!(v, 2);
        assert_eq!(items.len(), MAX_PICKS);
        assert_eq!((items[0].kind, items[0].title.as_str()), (Kind::Album, "p0"));
        assert!(parse_page(r#"{"svc":"spotify","type":"picks","data":{"items":[]}}"#).is_none(), "no read count");
    }

    #[test]
    fn parses_home_commands() {
        assert_eq!(parse_frame(r#"{"cmd":"skipAd"}"#), Some(FrameCmd::SkipAd(None)));
        assert_eq!(parse_frame(r#"{"cmd":"skipAd","svc":"ytm"}"#), Some(FrameCmd::SkipAd(Some(Svc::Ytm))));
        assert_eq!(parse_frame(r#"{"cmd":"replay","svc":"ytm","link":"watch?v=abcdefg"}"#), Some(FrameCmd::Replay { svc: Svc::Ytm, link: "watch?v=abcdefg".into() }));
        assert_eq!(parse_frame(r#"{"cmd":"replay","svc":"spotify","link":"watch?v=abcdefg"}"#), None, "link of the other service");
        assert_eq!(parse_frame(r#"{"cmd":"replay","svc":"ytm","link":"https://evil.example/"}"#), None);
        assert_eq!(parse_frame(r#"{"cmd":"openPick","svc":"spotify","id":4,"idx":2}"#), Some(FrameCmd::OpenPick { svc: Svc::Spotify, id: 4, idx: 2 }));
        assert_eq!(parse_frame(r#"{"cmd":"openPick","svc":"spotify","id":4}"#), None);
        assert_eq!(parse_frame(r#"{"cmd":"clearHistory"}"#), Some(FrameCmd::ClearHistory));
    }

    #[test]
    fn scheme_host_edge_cases() {
        assert_eq!(scheme_host("https://[::1]:8080/x"), Some(("https".into(), "::1".into())));
        assert_eq!(scheme_host("https://a.b?x"), Some(("https".into(), "a.b".into())));
        assert_eq!(scheme_host("https:///x"), None);
        assert_eq!(scheme_host("nothing"), None);
    }

    #[test]
    fn parses_volume() {
        assert_eq!(parse_frame(r#"{"cmd":"volume","svc":"spotify","v":0.4}"#), Some(FrameCmd::Volume { svc: Svc::Spotify, v: 0.4 }));
        assert_eq!(parse_frame(r#"{"cmd":"volume","svc":"ytm","v":1.5}"#), Some(FrameCmd::Volume { svc: Svc::Ytm, v: 1.5 }), "a boost");
        assert_eq!(parse_frame(r#"{"cmd":"volume","svc":"ytm","v":3}"#), Some(FrameCmd::Volume { svc: Svc::Ytm, v: 2.0 }));
        assert_eq!(parse_frame(r#"{"cmd":"volume","svc":"ytm","v":-2}"#), Some(FrameCmd::Volume { svc: Svc::Ytm, v: 0.0 }));
        assert_eq!(parse_frame(r#"{"cmd":"volume","svc":"ytm","v":"loud"}"#), None);
        assert_eq!(parse_frame(r#"{"cmd":"volume","v":0.5}"#), None, "needs a service");
    }

    #[test]
    fn parses_seek() {
        assert_eq!(parse_frame(r#"{"cmd":"seek","t":42.5}"#), Some(FrameCmd::Seek(42.5)));
        assert_eq!(parse_frame(r#"{"cmd":"seek","t":-1}"#), None);
        assert_eq!(parse_frame(r#"{"cmd":"seek","t":"soon"}"#), None);
        assert_eq!(parse_frame(r#"{"cmd":"seek"}"#), None);
    }

    #[test]
    fn parses_likes() {
        assert_eq!(parse_page(r#"{"svc":"ytm","type":"liked","data":{"liked":true}}"#), Some((Svc::Ytm, PageMsg::Liked(Some(true)))));
        assert_eq!(parse_page(r#"{"svc":"ytm","type":"liked","data":{"liked":null}}"#), Some((Svc::Ytm, PageMsg::Liked(None))));
        let body = r#"{"svc":"spotify","type":"likeResults","data":{"id":4,"done":false,"items":[
            {"title":"A","subtitle":"Band","art":"javascript:alert(1)","liked":true,"idx":0},
            {"title":"","idx":1},{"title":"B","idx":2},{"title":"C","idx":3},{"title":"D","idx":4},{"title":"E","idx":5},{"title":"F","idx":6}]}}"#;
        let Some((Svc::Spotify, PageMsg::LikeMatches { id: 4, outcome: Ok(m), done: false })) = parse_page(body) else { panic!("not parsed") };
        assert_eq!(m.len(), likes::MAX_MATCHES, "capped, untitled dropped");
        assert!(m[0].liked && m[0].art.is_none() && m[0].title == "A");
        assert_eq!(m[1].idx, 2);
        assert!(matches!(
            parse_page(r#"{"svc":"spotify","type":"likeResults","data":{"id":4,"error":""}}"#),
            Some((Svc::Spotify, PageMsg::LikeMatches { outcome: Err(_), done: true, .. }))
        ));
        assert_eq!(parse_page(r#"{"svc":"ytm","type":"likeSaved","data":{"id":4,"idx":2,"ok":true}}"#), Some((Svc::Ytm, PageMsg::LikeSaved { id: 4, idx: 2, ok: true })));
        assert_eq!(parse_page(r#"{"svc":"ytm","type":"likeSaved","data":{"id":4,"idx":2}}"#), None);
        assert_eq!(parse_frame(r#"{"cmd":"like","svc":"spotify"}"#), Some(FrameCmd::Like { svc: Svc::Spotify, q: None }));
        assert_eq!(parse_frame(r#"{"cmd":"like","svc":"ytm","q":"  my   song "}"#), Some(FrameCmd::Like { svc: Svc::Ytm, q: Some("my song".into()) }));
        assert_eq!(parse_frame(r#"{"cmd":"like"}"#), None);
        assert_eq!(
            parse_frame(r#"{"cmd":"likeSong","svc":"spotify","from":"ytm","title":"Song","artist":"Band"}"#),
            Some(FrameCmd::LikeSong { svc: Svc::Spotify, from: Svc::Ytm, title: "Song".into(), artist: "Band".into(), q: None })
        );
        assert!(parse_frame(r#"{"cmd":"likeSong","svc":"ytm","from":"ytm","title":"Song"}"#).is_some(), "no artist known");
        for bad in [r#"{"cmd":"likeSong","svc":"ytm","title":"Song"}"#, r#"{"cmd":"likeSong","svc":"ytm","from":"ytm","title":""}"#, r#"{"cmd":"likeSong","from":"ytm","title":"Song"}"#] {
            assert_eq!(parse_frame(bad), None, "{bad}");
        }
        assert_eq!(parse_frame(r#"{"cmd":"likePick","id":3,"idx":1}"#), Some(FrameCmd::LikePick { id: 3, idx: 1 }));
        assert_eq!(parse_frame(r#"{"cmd":"likeClose"}"#), Some(FrameCmd::LikeClose));
    }
}
