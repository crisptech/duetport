//! The running app: window, views, playback state and everything that reacts to it.

use crate::{
    UserEvent,
    discord::Discord,
    log::{log, redact},
    smtc::Smtc,
    tray::{Tray, TrayAction},
    views, winutil,
};
use duetport_core::{
    ServiceConfig, Svc,
    svc::PerSvc,
    history::History,
    layout::{main_layout, queue_beside, with_queue},
    elsewhere::{Answer, Elsewhere, For, Why},
    likes::{self, Likes},
    lyrics::{Lyrics, Status as LyricsStatus},
    popup::Popup,
    presence::{Presence, Update},
    matching,
    mixes::{self, Added, Mixes},
    protocol::{self, FrameCmd, MixFrom, PageMsg, SongRef},
    queue::{self, NewItem, Queue},
    search::{Hit, Kind, Search},
    settings::{Settings, WindowBounds},
    sleep::Sleep,
    state::{Effect, NowPlaying, Player},
    update,
};
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    time::{Instant, SystemTime, UNIX_EPOCH},
};
use tao::{
    dpi::{LogicalSize, PhysicalPosition},
    event_loop::{EventLoopProxy, EventLoopWindowTarget},
    platform::windows::{WindowBuilderExtWindows, WindowExtWindows},
    window::{Icon, Window, WindowBuilder, WindowId},
};
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Environment;
use wry::WebView;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub struct Mini {
    pub window: Window,
    pub view: WebView,
    pub ready: bool,
}

pub struct App {
    pub window: Window,
    pub frame: WebView,
    /// One per service that is on (`None`: switched off, so nothing of it is loaded).
    pub views: PerSvc<Option<WebView>>,
    pub cfgs: PerSvc<ServiceConfig>,
    pub env: ICoreWebView2Environment,
    pub proxy: EventLoopProxy<UserEvent>,
    pub player: Player,
    pub settings: Settings,
    pub settings_path: PathBuf,
    pub settings_open: bool,
    pub smtc: Option<Smtc>,
    pub tray: Option<Tray>,
    pub mini: Option<Mini>,
    pub frame_ready: bool,
    pub update: Option<update::Release>,
    pub update_due: bool,
    pub started: Instant,
    pub window_icon: Option<Icon>,
    pub quit: bool,
    /// Per service, then the frame.
    pub ready_logged: [bool; Svc::COUNT + 1],
    pub last_timeline: Instant,
    pub last_slow_tick: Instant,
    pub fixture: bool,
    pub search: Search,
    pub history: History,
    pub history_path: PathBuf,
    /// Debug builds' `--no-history`: test runs in a real profile leave the history alone.
    pub no_history: bool,
    /// When listening time was last added up, and the position then (to notice a replay).
    pub last_listen: Instant,
    pub last_pos: Option<f64>,
    pub last_history_save: Instant,
    /// What each service's own home page shows: (read count, items).
    pub picks: PerSvc<Option<(u32, Vec<Hit>)>>,
    /// A volume changed and settings.json has not been written since (saved on the slow tick).
    pub settings_dirty: bool,
    /// Skip ad was pressed: which service, and when (to see whether the site took the press).
    pub skip_pressed: Option<(Svc, Instant)>,
    /// The site ignored the press, so its view was brought up for the user to press Skip there;
    /// where to go back to when the ad ends: `None` = Home, `Some(svc)` = that service.
    pub skip_return: Option<(Svc, Option<Svc>)>,
    /// The site's own Skip button is ringed in this service's page, for the ad now playing.
    pub skip_pointed: Option<Svc>,
    /// The site's own Skip button, shown in the dock or the mini player.
    pub skip: crate::skip::SkipSlot,
    /// A hidden page that has not played anything yet gets its media load held back by
    /// Chromium until it is shown. While asked to play, such a page is shown at 1 x 1 px
    /// (since when), until its media moves or WAKE_MS pass.
    pub waking: PerSvc<std::cell::Cell<Option<Instant>>>,
    /// The page's media has really moved (a position past 0) since its document loaded.
    pub media_started: PerSvc<std::cell::Cell<bool>>,
    /// Hearts in the dock: the open "like it on another service" list, and songs liked there.
    pub likes: Likes,
    /// The mixed queue and its file.
    pub queue: Queue,
    pub queue_path: PathBuf,
    /// The user's own playlists and their file.
    pub mixes: Mixes,
    /// Songs their own service cannot play, looked for in the others.
    pub elsewhere: Elsewhere,
    /// Pages that are searching for one, to step back afterwards.
    pub looked: Vec<Svc>,
    /// The queue's row "Play on..." was opened for.
    pub play_on_row: Option<u32>,
    pub mixes_path: PathBuf,
    /// While a page is read: when it last said so.
    pub reading_since: Option<Instant>,
    /// The lyrics panel. It shares the queue panel's place: one of the two is open at a time.
    pub lyrics: Lyrics,
    /// The hold last sent to each page (`None`: not sent to its current document yet).
    pub hold_sent: PerSvc<Option<bool>>,
    pub sleep: Sleep,
    pub popup: Popup,
    pub toaster: crate::toast::Toaster,
    /// When the queue last asked a service to start a song (the self-test reads it).
    pub queue_started_ms: Option<u64>,
    /// A song played out here (the hold missed it) while the next one is elsewhere, or nothing is
    /// to follow: if the site now goes on by itself, that is paused.
    pub rolled: std::cell::Cell<Option<(Svc, Instant)>>,
    /// The Discord status: what it should show, and the link that shows it.
    pub presence: Presence,
    pub discord: Discord,
}

/// How long after Skip ad the site's ad may still show before its view is brought up.
const SKIP_GRACE_MS: u128 = 300;
/// A site's own next song starts this soon after a song that played out (SoundCloud: 1.9 s seen).
const ROLL_MS: u128 = 4_000;
/// How long a hidden page stays shown at 1 px for its player to load.
/// SoundCloud takes up to 8 s from the press to the first sound.
const WAKE_MS: u128 = 20_000;

/// Reading a page's songs is given up when nothing more comes in for this long.
const READ_IDLE_MS: u128 = 12_000;

/// Saved at most this often while music plays (and always on quit).
const HISTORY_SAVE_SECS: u64 = 30;

fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

impl App {
    pub fn now_ms(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }

    /// The service's web view, while it is switched on.
    pub fn view(&self, s: Svc) -> Option<&WebView> {
        self.views[s.idx()].as_ref()
    }

    // ---- services on and off ----------------------------------------------------------------

    /// Builds the web view of a service that is on. It stays hidden until it is shown.
    pub fn load_service(&mut self, svc: Svc) {
        let size = self.window.inner_size();
        let place = views::rect(main_layout(size.width, size.height, self.window.scale_factor()).content);
        match views::build_service(&self.window, place, self.env.clone(), &self.cfgs[svc.idx()], self.settings.theme, self.fixture, &self.proxy) {
            Ok(v) => {
                views::watch_loads(&v, svc, &self.proxy);
                self.views[svc.idx()] = Some(v);
            }
            Err(e) => {
                log(format!("{} view failed: {e}", svc.key()));
                let _ = self.player.load_result(svc, false);
            }
        }
    }

    /// Brings every part that keeps something per service in line with the switch.
    pub fn sync_service(&mut self, svc: Svc) -> Vec<Effect> {
        let on = self.settings.is_on(svc);
        let i = svc.idx();
        self.search.set_on(svc, on);
        self.queue.set_on(svc, on);
        self.sync_look();
        self.lyrics.page_reset(svc);
        self.picks[i] = None;
        self.hold_sent[i] = None;
        self.waking[i].set(None);
        self.media_started[i].set(false);
        self.player.set_on(svc, on)
    }

    /// The switch in Settings. Off: the service's page is closed, so it plays nothing and uses no
    /// memory; its sign-in, history and queued songs are kept. The last service stays on.
    pub fn set_service(&mut self, svc: Svc, on: bool) {
        if !self.settings.set_on(svc, on) {
            return;
        }
        log(format!("service {} switched {}", svc.key(), if on { "on" } else { "off" }));
        if !on {
            if self.mixes.reading.as_ref().is_some_and(|r| r.svc == svc) {
                self.stop_reading("its service was switched off");
            }
            if self.likes.finder.as_ref().is_some_and(|f| f.svc == svc) {
                self.likes.close();
            }
            self.skip_pressed = self.skip_pressed.filter(|s| s.0 != svc);
            self.skip_return = self.skip_return.filter(|s| s.0 != svc && s.1 != Some(svc));
            self.skip.spot[svc.idx()] = None;
            self.sync_skip();
            self.views[svc.idx()] = None;
        }
        let fx = self.sync_service(svc);
        if on {
            self.load_service(svc);
        }
        self.settings.last_service = self.player.shown.key().into();
        self.save_settings();
        self.apply(fx);
        self.sync_lyrics();
        self.layout();
        self.apply_visibility();
        self.push_search();
        self.push_home();
        self.push_mixes();
    }

    // ---- layout and visibility --------------------------------------------------------------

    fn main_layout(&self) -> duetport_core::layout::Layout {
        let size = self.window.inner_size();
        let scale = self.window.scale_factor();
        let l = main_layout(size.width, size.height, scale);
        if self.side_open() && queue_beside(size.width, scale) { with_queue(l, scale) } else { l }
    }

    /// Where a service's page goes in the main window.
    pub fn content(&self) -> duetport_core::layout::Rect {
        self.main_layout().content
    }

    pub fn layout(&self) {
        let size = self.window.inner_size();
        let l = self.main_layout();
        self.fit_skip(l.content);
        let _ = self.frame.set_bounds(views::rect(l.frame));
        for svc in Svc::ALL {
            let Some(v) = self.view(svc).filter(|_| self.skip.shown.get().is_none_or(|s| s.svc != svc)) else { continue };
            // Full size, but just past the window's right edge, where none of it shows.
            let r = if self.offstage(svc) { duetport_core::layout::Rect { x: size.width as i32 + 8, ..l.content } } else { l.content };
            let _ = v.set_bounds(views::rect(r));
        }
        // A resize can move the side panel from beside the page to over it, or back.
        if self.side_open() {
            self.apply_visibility();
        } else {
            self.notify_moved();
        }
    }

    /// The side panel is open: the queue or the lyrics.
    fn side_open(&self) -> bool {
        self.queue.open || self.lyrics.open
    }

    /// Opens or closes the queue or the lyrics; opening one closes the other.
    fn set_side(&mut self, queue: bool, lyrics: bool) {
        self.queue.open = queue;
        self.lyrics.open = lyrics;
        if self.side_open() {
            self.close_likes();
        }
        self.sync_lyrics();
        self.layout();
        self.apply_visibility();
        self.push_state();
        self.push_lyrics();
    }

    /// The side panel sits beside the service page (else, in a narrow window, it covers it).
    pub fn queue_beside(&self) -> bool {
        queue_beside(self.window.inner_size().width, self.window.scale_factor())
    }

    pub fn notify_moved(&self) {
        views::notify_moved(&self.frame);
        self.views.iter().flatten().for_each(views::notify_moved);
    }

    /// A panel (settings, Home with search, or the like list) covers the content area; otherwise
    /// the chosen service shows. A service page is its own window on top of the frame, so it
    /// steps aside while the like list is open.
    fn panel_open(&self) -> bool {
        self.settings_open || self.search.open || self.likes.finder.is_some() || self.mixes.pick || self.elsewhere.open || (self.side_open() && !self.queue_beside())
    }

    /// The page the user sees. One that could not load stays hidden: the frame says so instead
    /// of WebView2's own error page.
    pub fn on_screen(&self, svc: Svc) -> bool {
        self.up(svc)
    }

    pub fn main_hwnd(&self) -> isize {
        self.window.hwnd()
    }

    fn up(&self, svc: Svc) -> bool {
        !self.panel_open() && svc == self.player.shown && !self.player.get(svc).load_failed
    }

    /// A page a like search runs in or whose songs are being read, kept shown outside the window while hidden: a hidden page
    /// draws no frames (0 in 4 s), and since 2026-12-20 Spotify then draws no like buttons.
    fn offstage(&self, svc: Svc) -> bool {
        !self.up(svc) && (self.likes.finder.as_ref().is_some_and(|f| f.svc == svc) || self.mixes.reading.as_ref().is_some_and(|r| r.svc == svc))
    }

    pub fn apply_visibility(&self) {
        for svc in Svc::ALL {
            if let Some(v) = self.view(svc) {
                let _ = v.set_visible(self.up(svc) || self.offstage(svc) || self.skip.shown.get().is_some_and(|s| s.svc == svc));
            }
        }
        self.notify_moved();
    }

    pub fn show(&mut self, svc: Svc) {
        if !self.player.is_on(svc) {
            return;
        }
        self.player.shown = svc;
        self.settings_open = false;
        self.mixes.pick = false;
        self.close_likes();
        // Shown for real now: give a page that was woken at 1 px its full size at once.
        if self.waking[svc.idx()].take().is_some() {
            self.layout();
        }
        if self.search.open {
            self.search.open = false;
            self.push_search();
        }
        self.apply_visibility();
        if self.settings.last_service != svc.key() {
            self.settings.last_service = svc.key().into();
            self.save_settings();
        }
        log(format!("show {}", svc.key()));
        self.push_state();
    }

    pub fn show_main(&mut self) {
        self.window.set_visible(true);
        self.window.set_minimized(false);
        self.window.set_focus();
        self.layout();
    }

    pub fn hide_to_tray(&mut self) {
        self.window.set_visible(false);
        log("hidden to tray");
    }

    // ---- state out ------------------------------------------------------------------------

    pub fn state_json(&self) -> Value {
        let mut s = self.player.to_json(self.now_ms());
        let o = s.as_object_mut().unwrap();
        o.insert("version".into(), json!(VERSION));
        o.insert("settingsOpen".into(), json!(self.settings_open));
        o.insert("homeOpen".into(), json!(self.search.open));
        o.insert("miniOpen".into(), json!(self.mini.is_some()));
        for svc in Svc::ALL {
            if let Some(v) = o.get_mut(svc.key()).and_then(Value::as_object_mut) {
                v.insert("volume".into(), json!(self.settings.volume(svc)));
            }
        }
        o.insert(
            "settings".into(),
            json!({
                "theme": self.settings.theme,
                "adMute": self.settings.ad_mute,
                "updateCheck": self.settings.update_check,
                "closeToTray": self.settings.close_to_tray,
                "miniOnTop": self.settings.mini_on_top,
                "history": self.settings.history,
                "songPopup": self.settings.song_popup,
                "elsewhere": self.settings.elsewhere,
                "discord": self.settings.discord,
            }),
        );
        o.insert("discordLink".into(), self.discord.link.to_json());
        o.insert("update".into(), self.update.as_ref().map(|r| json!({ "version": r.version, "url": r.url })).unwrap_or(Value::Null));
        o.insert("updateDue".into(), json!(self.update_due));
        o.insert("updateApi".into(), json!(update::RELEASES_API));
        let key = self.player.now_playing(self.now_ms()).and_then(|n| n.track).map(|t| likes::track_key(&t.title, &t.artist));
        o.insert("likes".into(), self.likes.to_json(key.as_deref()));
        let mut q = self.queue.to_json();
        q["beside"] = json!(self.queue_beside());
        o.insert("queue".into(), q);
        let on: Vec<Svc> = Svc::ALL.into_iter().filter(|s| self.can_look(*s)).collect();
        o.insert("elsewhere".into(), self.elsewhere.to_json(&on));
        let track = self.player.now_playing(self.now_ms()).filter(|n| !n.in_ad).and_then(|n| Some((n.svc, n.track?.link?)));
        o.insert("mixes".into(), self.mixes.state_json(track.as_ref().map(|(s, l)| (*s, l.as_str()))));
        o.insert("lyrics".into(), json!({ "open": self.lyrics.open, "beside": self.queue_beside() }));
        o.insert("sleep".into(), self.sleep.to_json(self.now_ms()));
        if let Some(n) = o.get_mut("nowPlaying").and_then(Value::as_object_mut) {
            let np = self.player.now_playing(self.now_ms());
            n.insert("skipRoom".into(), self.skip_json());
            // Next goes to the queue while songs wait; the playing song can be queued when it has a link.
            if self.queue_takes_next() {
                n.insert("canNext".into(), json!(true));
            }
            n.insert("canQueue".into(), json!(np.is_some_and(|n| !n.in_ad && n.track.is_some_and(|t| t.link.is_some()))));
        }
        s
    }

    /// Next goes to the queue: songs wait and no ad plays.
    fn queue_takes_next(&self) -> bool {
        self.queue.wants_hold() && !self.player.owner().is_some_and(|o| self.player.in_ad(o))
    }

    /// Sends the state to the frame and mini player, and updates media controls and the tray.
    pub fn push_state(&mut self) {
        let js = format!("window.dp && window.dp.update({})", self.state_json());
        if self.frame_ready {
            let _ = self.frame.evaluate_script(&js);
        }
        if let Some(m) = &self.mini
            && m.ready
        {
            let _ = m.view.evaluate_script(&js);
        }
        self.update_smtc(true);
        let np = self.player.now_playing(self.now_ms());
        let can_next = np.as_ref().is_some_and(|n| n.can_next) || self.queue_takes_next();
        if let Some(t) = &mut self.tray {
            let tip = match &np {
                Some(n) => {
                    let title = n.track.as_ref().map(|t| t.title.as_str()).unwrap_or("");
                    format!("Duetport: {}{}", if n.playing { "" } else { "paused, " }, if title.is_empty() { n.svc.label() } else { title })
                }
                None => "Duetport".into(),
            };
            t.update(np.as_ref().is_some_and(|n| n.playing), can_next, np.as_ref().is_some_and(|n| n.can_previous), &tip);
        }
    }

    fn update_smtc(&mut self, force_timeline: bool) {
        let now = self.now_ms();
        let np = self.player.now_playing(now);
        let queue_next = self.queue_takes_next();
        let Some(smtc) = &mut self.smtc else { return };
        match np {
            None => {
                let _ = smtc.set_status(None);
            }
            Some(n) => {
                let (title, artist, art) = match &n.track {
                    Some(t) => (t.title.as_str(), t.artist.as_str(), t.artwork.as_deref()),
                    None => (n.svc.label(), "", None),
                };
                let title = if n.in_ad && title.is_empty() { "Advertisement" } else { title };
                if let Err(e) = smtc.set_meta(title, artist, art) {
                    log(format!("media controls: metadata not set ({e})"));
                }
                let _ = smtc.set_status(Some(n.playing));
                let _ = smtc.set_buttons(n.can_next || queue_next, n.can_previous);
                if force_timeline || self.last_timeline.elapsed().as_secs() >= 5 {
                    if let (Some(p), Some(d)) = (n.position, n.duration) {
                        let _ = smtc.set_timeline(p, d);
                    }
                    self.last_timeline = Instant::now();
                }
            }
        }
    }

    /// Sends the search state (query, per-service status and results) to the frame.
    pub fn push_search(&self) {
        if self.frame_ready {
            let _ = self.frame.evaluate_script(&format!("window.dp && window.dp.search({})", self.search.to_json()));
        }
    }

    /// Sends the lyrics on show to the frame (only when they changed; the state carries none).
    pub fn push_lyrics(&self) {
        if self.frame_ready {
            let _ = self.frame.evaluate_script(&format!("window.dp && window.dp.lyrics({})", self.lyrics.to_json()));
        }
    }

    /// Asks the playing service's page for its lyrics while the panel is open, and stops asking
    /// when it closes or another service plays. The words themselves are never logged.
    fn sync_lyrics(&mut self) {
        let (tell, changed) = self.lyrics.sync(&self.player, self.now_ms());
        for (svc, on) in tell {
            self.page_cmd(svc, "lyrics", Some(json!({ "on": on })));
        }
        if let Some(svc) = self.lyrics.waiting() {
            self.page_cmd(svc, "lyricsPoll", None);
        }
        if changed {
            if self.lyrics.status() == LyricsStatus::Failed {
                log("lyrics: the page did not answer in time");
            }
            self.push_lyrics();
        }
    }

    /// Home's data: listening history, stats and each service's home picks.
    pub fn home_json(&self) -> Value {
        let mut h = self.history.to_json(self.settings.history, unix_now());
        let picks = |svc: Svc| match &self.picks[svc.idx()] {
            Some((v, items)) => json!({
                "id": v,
                "items": items.iter().map(|p| json!({ "kind": p.kind.key(), "title": p.title, "subtitle": p.subtitle, "art": p.art, "idx": p.idx })).collect::<Vec<_>>(),
            }),
            None => json!({ "id": 0, "items": [] }),
        };
        h["picks"] = Svc::ALL.into_iter().map(|s| (s.key().to_string(), picks(s))).collect::<serde_json::Map<_, _>>().into();
        h
    }

    pub fn push_home(&self) {
        if self.frame_ready {
            let _ = self.frame.evaluate_script(&format!("window.dp && window.dp.home({})", self.home_json()));
        }
    }

    /// Adds the time since the last tick to the track that owns the bar, while it plays here and
    /// is not an ad. A new track (or the same one from the top again) starts a new play.
    fn track_listening(&mut self) {
        let dt = self.last_listen.elapsed().as_secs_f64();
        self.last_listen = Instant::now();
        if !self.settings.history || self.no_history {
            return;
        }
        let Some(np) = self.player.now_playing(self.now_ms()) else { return };
        let Some(t) = np.track.as_ref().filter(|t| !t.title.is_empty()) else { return };
        if np.in_ad {
            return;
        }
        let same = self.history.current().is_some_and(|c| c.svc == np.svc && c.title == t.title && c.artist == t.artist);
        let replayed = matches!((self.last_pos, np.position), (Some(before), Some(now)) if now + 5.0 < before && now < 10.0);
        if !same || replayed {
            self.history.begin(np.svc, t, np.duration, unix_now());
        }
        self.last_pos = np.position;
        if np.playing && self.history.listen(dt, t.link.as_deref(), np.duration) {
            self.push_home();
        }
    }

    pub fn save_history(&mut self) {
        if !self.history.dirty {
            return;
        }
        match self.history.save(&self.history_path) {
            Ok(()) => self.last_history_save = Instant::now(),
            Err(e) => log(format!("history not saved: {e}")),
        }
    }

    /// Rings the site's own Skip button in its page; with the keyboard there, Enter presses it.
    fn point_at_skip(&self, svc: Svc) {
        if let Some(v) = self.view(svc) {
            let _ = v.focus();
        }
        self.page_cmd(svc, "skipPoint", None);
    }

    /// Skip ad presses the site's own Skip button. If the ad is still on a moment later, the site
    /// did not take a scripted press, so its view comes up and the user presses Skip there; when
    /// the ad ends, the view they were on comes back (unless they moved on themselves).
    fn check_skip(&mut self) {
        if let Some((svc, _)) = self.skip_pressed.filter(|(_, at)| at.elapsed().as_millis() >= SKIP_GRACE_MS) {
            self.skip_pressed = None;
            if self.player.in_ad(svc) && self.player.can_skip_ad(svc) {
                let on_screen = !self.panel_open() && self.player.shown == svc;
                log(format!("skip ad: {} kept the ad on; pointing at its own Skip button", svc.key()));
                self.skip_pointed = Some(svc);
                if !on_screen {
                    let back = if self.search.open { None } else { Some(self.player.shown) };
                    self.skip_return = Some((svc, back));
                    self.show_main();
                    self.show(svc);
                }
                self.point_at_skip(svc);
                self.push_state();
            } else {
                log(format!("skip ad: {} ad ended", svc.key()));
            }
        }
        self.skip_late();
        if self.skip_pointed.is_some_and(|s| !self.player.in_ad(s)) {
            self.skip_pointed = None;
            self.push_state();
        }
        if let Some((svc, back)) = self.skip_return {
            let still_there = !self.panel_open() && self.player.shown == svc;
            if !still_there {
                self.skip_return = None;
            } else if !self.player.in_ad(svc) {
                self.skip_return = None;
                log(format!("skip ad: {} ad over, back to {}", svc.key(), back.map_or("Home", |b| b.key())));
                match back {
                    Some(b) => self.show(b),
                    None => self.set_home_open(true),
                }
            }
        }
    }

    /// Called every 250 ms (200 ms in the self-test).
    pub fn tick(&mut self) {
        self.check_wake();
        self.track_listening();
        self.check_skip();
        self.sync_skip();
        let fx = self.queue.tick(&self.player, self.now_ms());
        self.apply_queue(fx);
        self.sync_hold();
        self.sync_lyrics();
        self.check_sleep();
        self.check_popup();
        self.check_reading();
        self.check_elsewhere();
        self.check_discord();
        // While a search runs, ask the pages for their results. Asking from here keeps working
        // when a hidden page's own timers are slowed down.
        if self.search.any_searching() {
            for s in Svc::ALL {
                if self.search.searching(s) {
                    self.page_cmd(s, "searchPoll", None);
                }
            }
            let (changed, sends) = self.search.check_timeouts(self.now_ms());
            if changed {
                if sends.is_empty() {
                    log("search: a service did not answer in time");
                }
                self.send_searches(sends);
                self.push_search();
            }
        }
        // The like list's search: the same polling, from here.
        if let Some(s) = self.likes.searching() {
            self.page_cmd(s, "searchPoll", None);
        }
        if let Some(s) = self.likes.saving() {
            self.page_cmd(s, "likePoll", None);
        }
        if self.likes.check_timeout(self.now_ms()) {
            log("like: the page did not answer in time");
            self.like_next();
            self.push_state();
        }
        if self.last_slow_tick.elapsed().as_millis() < 950 {
            return;
        }
        self.last_slow_tick = Instant::now();
        if self.player.now_playing(self.now_ms()).is_some_and(|n| n.playing) {
            self.update_smtc(false);
        }
        if self.settings_dirty {
            self.settings_dirty = false;
            self.save_settings();
        }
        self.save_queue();
        self.save_mixes();
        if self.history.dirty && self.last_history_save.elapsed().as_secs() >= HISTORY_SAVE_SECS {
            self.save_history();
        }
        #[cfg(debug_assertions)]
        self.dev_probe();
    }

    /// Debug builds only: runs `<data>/probe-<service|frame>.js` in that page once and writes
    /// the result to `probe-<name>.out.json`, for looking at a real page while adapting to it.
    #[cfg(debug_assertions)]
    fn dev_probe(&self) {
        let pages = Svc::ALL.into_iter().filter_map(|s| Some((s.key(), self.view(s)?))).chain([("frame", &self.frame)]);
        for (name, view) in pages {
            let js_path = self.settings_path.with_file_name(format!("probe-{name}.js"));
            let Ok(js) = std::fs::read_to_string(&js_path) else { continue };
            let _ = std::fs::remove_file(&js_path);
            let out = js_path.with_extension("out.json");
            let _ = view.evaluate_script_with_callback(&js, move |v| {
                let _ = std::fs::write(&out, v);
            });
        }
    }

    // ---- home and search ---------------------------------------------------------------------

    /// Home holds the search box, so opening one opens the other.
    pub fn set_home_open(&mut self, open: bool) {
        self.search.open = open;
        if open {
            self.settings_open = false;
            self.mixes.pick = false;
            self.end_play_on();
            let _ = self.frame.focus();
        }
        self.apply_visibility();
        self.push_state();
        self.push_search();
    }

    /// Runs `q` in every service. The query itself is not logged.
    pub fn start_search(&mut self, q: String, now: bool) {
        if !self.search.open {
            self.set_home_open(true);
        }
        let sends = self.search.start(q, now, self.now_ms());
        self.send_searches(sends);
        self.push_search();
    }

    /// Sends searches to the pages. Logs only the query's length, never the query.
    fn send_searches(&mut self, sends: Vec<duetport_core::search::Dispatch>) {
        for d in sends {
            // The user's own search takes the page over; a lookup there is asked again later.
            self.elsewhere.interrupted(d.svc);
            self.looked.retain(|s| *s != d.svc);
            log(format!("search {} to {} ({} characters)", d.id, d.svc.key(), d.query.chars().count()));
            self.page_cmd(d.svc, "search", Some(json!({ "id": d.id, "q": d.query })));
        }
    }

    /// Opens a result in its service: closes the panel, shows that service and lets its page
    /// open the item the site's own way.
    pub fn pick(&mut self, svc: Svc, id: u32, idx: u32) {
        let Some(hit) = self.search.hit(svc, id, idx) else {
            log("search: picked result is no longer current");
            return;
        };
        log(format!("search {id}: open {} {} in {}", hit.kind.key(), idx, svc.key()));
        // The title lets the page check it still lists the same thing under that idx.
        self.page_cmd(svc, "pick", Some(json!({ "id": id, "idx": idx, "title": hit.title })));
        self.show(svc);
    }

    /// Opens one of a service's home picks the site's own way. Songs start playing and Home
    /// stays up; anything else (an album, a playlist) is shown in its service.
    pub fn open_pick(&mut self, svc: Svc, id: u32, idx: u32) {
        let Some((v, items)) = &self.picks[svc.idx()] else { return };
        let Some(p) = items.iter().find(|p| p.idx == idx).filter(|_| *v == id) else {
            log("home: picked item is no longer current");
            return;
        };
        let plays = matches!(p.kind, Kind::Song | Kind::Video | Kind::Episode);
        log(format!("home: open {} pick {idx} in {}", p.kind.key(), svc.key()));
        self.page_cmd(svc, "openPick", Some(json!({ "v": id, "idx": idx, "title": p.title })));
        if !plays {
            self.show(svc);
        }
    }

    fn on_picks(&mut self, svc: Svc, v: u32, items: Vec<Hit>) {
        // An empty read (the page is elsewhere, or still loading) keeps the last good one.
        if items.is_empty() {
            return;
        }
        let changed = self.picks[svc.idx()].as_ref().is_none_or(|(_, old)| *old != items);
        if changed {
            log(format!("home: {} picks from {}", items.len(), svc.key()));
        }
        self.picks[svc.idx()] = Some((v, items));
        if changed {
            self.push_home();
        }
    }

    fn on_results(&mut self, svc: Svc, id: u32, outcome: Result<Vec<duetport_core::search::Hit>, String>, done: bool) {
        let summary = match &outcome {
            Ok(h) => format!("{} results", h.len()),
            Err(e) => format!("failed: {e}"),
        };
        let was_done = self.search.done_ms(svc).is_some();
        let first = self.search.took_ms(svc).is_none();
        if !self.search.answer(svc, id, outcome, done, self.now_ms()) {
            return;
        }
        // Times of this search, read before a pending one replaces it.
        let (took, settled) = (self.search.took_ms(svc), self.search.done_ms(svc));
        if let (Some(ms), false) = (settled, was_done) {
            log(format!("search {id}: {} {summary} in {ms} ms (first shown at {} ms)", svc.key(), took.unwrap_or(ms)));
        } else if first && settled.is_none() {
            log(format!("search {id}: {} first {summary} at {} ms", svc.key(), took.unwrap_or(0)));
        }
        let next = self.search.take_pending(svc, self.now_ms());
        self.send_searches(next.into_iter().collect());
        self.push_search();
    }

    // ---- likes ----------------------------------------------------------------------------

    /// A heart in the dock. Its own service: press that site's like button for the playing song
    /// (only if it is not liked yet: pressing it again would undo it). Another service: look
    /// the song up there and list the matches for the user to pick. Titles are not logged.
    pub fn like(&mut self, svc: Svc, q: Option<String>) {
        let Some(np) = self.player.now_playing(self.now_ms()) else { return };
        let Some(t) = np.track.as_ref().filter(|t| !t.title.is_empty() && !np.in_ad) else { return };
        if svc == np.svc {
            if np.liked != Some(true) {
                log(format!("like: pressing {}'s like button for the playing song", svc.key()));
                self.page_cmd(svc, "like", None);
            }
            return;
        }
        let (from, title, artist) = (np.svc, t.title.clone(), t.artist.clone());
        self.like_song(svc, from, &title, &artist, q);
    }

    /// Lists `svc`'s matches for a song, for the user to pick from. Titles are not logged.
    pub fn like_song(&mut self, svc: Svc, from: Svc, title: &str, artist: &str, q: Option<String>) {
        if !self.player.is_on(svc) {
            return;
        }
        // The list moves to another service: the page that searched for it goes back first.
        if self.likes.finder.as_ref().is_some_and(|f| f.svc != svc) {
            self.close_likes();
        }
        let Some((id, query)) = self.likes.start(svc, from, title, artist, q, self.now_ms()) else { return self.push_state() };
        self.elsewhere.interrupted(svc);
        self.looked.retain(|s| *s != svc);
        self.end_play_on();
        log(format!("like {id}: looking for a song in {} ({} characters)", svc.key(), query.chars().count()));
        self.page_cmd(svc, "likeSearch", Some(json!({ "id": id, "q": query })));
        self.layout();
        self.apply_visibility();
        self.push_state();
    }

    /// Closes the like list; its service's page goes back to where it was before the search.
    pub fn close_likes(&mut self) -> bool {
        let Some(svc) = self.likes.finder.as_ref().map(|f| f.svc) else { return false };
        self.likes.close();
        self.page_cmd(svc, "likeEnd", None);
        self.layout();
        self.apply_visibility();
        true
    }

    pub fn like_pick(&mut self, id: u32, idx: u32) {
        match self.likes.pick(id, idx, self.now_ms()) {
            Some((svc, m)) => {
                log(format!("like {id}: pressing {}'s like button for match {idx}", svc.key()));
                self.page_cmd(svc, "likePick", Some(json!({ "id": id, "idx": idx, "title": m.title })));
            }
            None if self.likes.finder.as_ref().is_some_and(|f| f.waiting.contains(&idx)) => log(format!("like {id}: match {idx} waits for the like before it")),
            None => log(format!("like {id}: match {idx} was already liked (or is no longer listed)")),
        }
        self.push_state();
    }

    /// Songs picked while another like was being saved are pressed one after another.
    fn like_next(&mut self) {
        if let Some((svc, id, m)) = self.likes.next_waiting(self.now_ms()) {
            log(format!("like {id}: pressing {}'s like button for match {}", svc.key(), m.idx));
            self.page_cmd(svc, "likePick", Some(json!({ "id": id, "idx": m.idx, "title": m.title })));
        }
    }

    // ---- queue, sleep timer, song pop-up -----------------------------------------------------

    pub fn save_queue(&mut self) {
        if self.queue.dirty
            && let Err(e) = self.queue.save(&self.queue_path)
        {
            log(format!("queue not saved: {e}"));
        }
    }

    fn apply_queue(&mut self, fx: Vec<queue::Action>) {
        let mut changed = false;
        for a in fx {
            match a {
                queue::Action::Open { svc, link } => {
                    self.queue_started_ms = Some(self.now_ms());
                    log(format!("queue: start a song in {} ({} waiting)", svc.key(), self.queue.items().len()));
                    self.page_cmd(svc, "open", Some(json!({ "link": link })));
                }
                queue::Action::Play(s) => {
                    log(format!("queue: {} stopped just after the start; pressing play again", s.key()));
                    self.page_cmd(s, "play", None);
                }
                queue::Action::Pause(s) => {
                    log(format!("queue: {} went on past the song's end; pausing it", s.key()));
                    self.page_cmd(s, "pause", None);
                }
                queue::Action::Look { id, song, why } => {
                    let places = matching::others(song.svc, |s| self.can_look(s));
                    log(format!("elsewhere: a {} song cannot play ({why:?}); looking in {} other service(s)", song.svc.key(), places.len()));
                    changed = true;
                    if !self.elsewhere.look(song, why, For::Queue(id), places, self.now_ms()) {
                        let fx = self.queue.found(id, None, &self.player, self.now_ms());
                        self.apply_queue(fx);
                    }
                }
                queue::Action::Changed => changed = true,
            }
        }
        if changed {
            if let Some(n) = self.queue.note() {
                log(format!("queue: {}", if self.queue.stopped() { "stopped, songs would not start" } else if n.contains("skipped") { "a song did not start; skipped" } else { "note" }));
            }
            self.save_queue();
            self.push_state();
        }
    }

    fn queue_add(&mut self, n: NewItem, from: &str) {
        let svc = n.svc;
        match self.queue.add(n) {
            Some(_) => log(format!("queue: added a {} song from {from} ({} waiting)", svc.key(), self.queue.items().len())),
            None => log(format!("queue: full ({} songs), nothing added", queue::MAX_ITEMS)),
        }
        self.save_queue();
        self.push_state();
    }

    /// A + was pressed: the song goes to the mix being added to, else to the queue.
    pub fn add_song(&mut self, n: NewItem, from: &str) {
        match self.mixes.adding() {
            Some(id) => {
                self.mix_add(id, n, from);
            }
            None => self.queue_add(n, from),
        }
    }

    // ---- play it elsewhere ---------------------------------------------------------------------

    /// This service's page can be asked for a song.
    fn can_look(&self, svc: Svc) -> bool {
        let s = self.player.get(svc);
        self.settings.is_on(svc) && self.view(svc).is_some() && s.loaded && !s.load_failed
    }

    pub fn sync_look(&mut self) {
        let on = Svc::ALL.into_iter().filter(|s| self.settings.is_on(*s)).count();
        // One service on is enough when the song's own is off.
        self.queue.set_look(self.settings.elsewhere && on > 0);
    }

    /// Keeps a lookup going: sends the searches it still owes, polls the pages, and acts on what
    /// it came to. The user's own searches and lists go first, and nothing is asked during an ad.
    fn check_elsewhere(&mut self) {
        let was = self.elsewhere.to_json(&[]);
        if let Some(For::Queue(id)) = self.elsewhere.looking()
            && self.queue.looking() != Some(id)
        {
            log("elsewhere: no longer needed");
            self.elsewhere.cancel();
            self.step_back();
        }
        for svc in self.elsewhere.asked() {
            if self.can_look(svc) {
                self.page_cmd(svc, "searchPoll", None);
            } else {
                self.elsewhere.gone(svc);
            }
        }
        if self.elsewhere.looking().is_some() {
            let ad = self.player.owner().is_some_and(|o| self.player.in_ad(o));
            let free = |s: Svc| {
                !ad && !self.player.in_ad(s)
                    && !self.search.searching(s)
                    && self.likes.finder.as_ref().is_none_or(|f| f.svc != s)
                    && self.mixes.reading.as_ref().is_none_or(|r| r.svc != s)
            };
            let sends = self.elsewhere.send(free, self.now_ms());
            for d in sends {
                log(format!("elsewhere {}: asking {} ({} characters)", d.id, d.svc.key(), d.query.chars().count()));
                self.page_cmd(d.svc, "lookSearch", Some(json!({ "id": d.id, "q": d.query })));
                self.looked.push(d.svc);
            }
        }
        if let Some(a) = self.elsewhere.tick(self.now_ms()) {
            self.on_answer(a);
        } else if was != self.elsewhere.to_json(&[]) {
            self.push_state();
        }
    }

    /// The pages that searched go back to where they were.
    fn step_back(&mut self) {
        for svc in std::mem::take(&mut self.looked) {
            self.page_cmd(svc, "lookEnd", None);
        }
    }

    fn on_answer(&mut self, a: Answer) {
        self.step_back();
        let now = self.now_ms();
        let fx = match a {
            Answer::Sure { who, song } => {
                log(format!("elsewhere: sure match in {}", song.svc.key()));
                match who {
                    For::Queue(id) => self.queue.found(id, Some(song), &self.player, now),
                    For::User => return self.play_other(song),
                }
            }
            Answer::Unsure { who, offers } => {
                log(format!("elsewhere: no sure match, {offers} look-alikes"));
                match who {
                    For::Queue(id) => self.queue.found(id, None, &self.player, now),
                    For::User => Vec::new(),
                }
            }
        };
        self.apply_queue(fx);
        self.push_state();
    }

    /// The user chose where a song plays: now, and no longer from its place in the queue.
    fn play_other(&mut self, song: NewItem) {
        log(format!("elsewhere: playing it in {}", song.svc.key()));
        let mut fx = match self.play_on_row.take() {
            Some(row) => self.queue.remove(row),
            None => Vec::new(),
        };
        fx.extend(self.queue.play_song(song, &self.player, self.now_ms()));
        self.apply_visibility();
        self.apply_queue(fx);
        self.push_state();
    }

    /// The song a row or the dock shows. One without a link of its own (Go+ only) has none here.
    fn song_of(&self, r: &SongRef) -> Option<NewItem> {
        match r {
            SongRef::Playing => {
                let n = self.player.now_playing(self.now_ms()).filter(|n| !n.in_ad)?;
                let t = n.track.filter(|t| !t.title.is_empty())?;
                Some(NewItem { svc: n.svc, link: t.link.unwrap_or_default(), title: t.title, artist: t.artist, art: t.artwork })
            }
            SongRef::Hit { svc, id, idx } => {
                let h = self.search.hit(*svc, *id, *idx).filter(|h| matches!(h.kind, Kind::Song | Kind::Video))?;
                Some(NewItem { svc: *svc, link: h.link.clone().unwrap_or_default(), title: h.title.clone(), artist: matching::first_artist(&h.subtitle).into(), art: h.art.clone() })
            }
            SongRef::Queue(id) => self.queue.items().iter().find(|i| i.id == *id).map(|i| NewItem { svc: i.svc, link: i.link.clone(), title: i.title.clone(), artist: i.artist.clone(), art: i.art.clone() }),
            SongRef::Mix { id, song } => self.mixes.songs(*id, Some(*song)).into_iter().next(),
            SongRef::Recent { svc, link } => self.history.plays().iter().rev().find(|p| p.svc == *svc && p.link.as_ref() == Some(link)).map(|p| NewItem {
                svc: *svc,
                link: link.clone(),
                title: p.title.clone(),
                artist: p.artist.clone(),
                art: p.art.clone(),
            }),
        }
    }

    fn play_on(&mut self, r: SongRef) {
        let Some(song) = self.song_of(&r) else { return };
        self.close_likes();
        self.mixes.pick = false;
        self.play_on_row = if let SongRef::Queue(id) = r { Some(id) } else { None };
        let places = matching::others(song.svc, |s| self.can_look(s));
        self.elsewhere.ask(song);
        // Only one place to look: look there right away.
        if let [only] = places[..] {
            self.play_on_in(only);
        }
        self.apply_visibility();
        self.push_state();
    }

    fn play_on_in(&mut self, svc: Svc) {
        let Some(song) = self.elsewhere.song().cloned().filter(|s| s.svc != svc && self.can_look(svc)) else { return };
        // A lookup the queue waits for is over: the user decides now.
        self.elsewhere.look(song, Why::Asked, For::User, vec![svc], self.now_ms());
        self.push_state();
    }

    /// Closes the list; a page still looking for it steps back.
    fn end_play_on(&mut self) {
        self.elsewhere.close();
        if self.elsewhere.looking().is_none() {
            self.step_back();
        }
        self.play_on_row = None;
    }

    fn close_play_on(&mut self) {
        self.end_play_on();
        self.apply_visibility();
        self.push_state();
    }

    // ---- mixes ---------------------------------------------------------------------------------

    pub fn save_mixes(&mut self) {
        if self.mixes.dirty
            && let Err(e) = self.mixes.save(&self.mixes_path)
        {
            log(format!("mixes not saved: {e}"));
        }
    }

    pub fn push_mixes(&self) {
        if self.frame_ready {
            let on = Svc::ALL.map(|s| self.settings.is_on(s));
            let _ = self.frame.evaluate_script(&format!("window.dp && window.dp.mixes({})", self.mixes.to_json(&on)));
        }
    }

    /// After any change to a mix: to disk, to the window, and the dock's part of it.
    fn mixes_changed(&mut self) {
        self.save_mixes();
        self.push_mixes();
        self.push_state();
    }

    fn mix_add(&mut self, id: u32, n: NewItem, from: &str) -> Added {
        let svc = n.svc;
        let r = self.mixes.add(id, n);
        log(format!("mix: a {} song from {from}: {r:?}", svc.key()));
        self.mixes_changed();
        r
    }

    /// The song playing now, when it has a link to keep.
    fn playing_song(&self) -> Option<NewItem> {
        let n = self.player.now_playing(self.now_ms()).filter(|n| !n.in_ad)?;
        let t = n.track?;
        Some(NewItem { svc: n.svc, link: t.link?, title: t.title, artist: t.artist, art: t.artwork })
    }

    /// Shows Home with the open mix's list (or the note about why there is none).
    fn show_mixes(&mut self) {
        if self.search.open {
            self.mixes_changed();
        } else {
            self.push_mixes();
            self.set_home_open(true);
            self.save_mixes();
        }
    }

    /// The pages' own + says where it adds to.
    fn sync_adding(&self) {
        let arg = json!({ "mix": self.mixes.adding_name() });
        for svc in Svc::ALL {
            self.page_cmd(svc, "addTo", Some(arg.clone()));
        }
    }

    fn seed() -> u64 {
        SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(7)
    }

    fn play_mix(&mut self, id: u32, song: Option<u32>, shuffle: bool) {
        let Some(name) = self.mixes.get(id).map(|m| m.name.clone()) else { return };
        let mut songs = self.mixes.songs(id, song);
        if shuffle {
            queue::shuffle(&mut songs, Self::seed());
        }
        log(format!("mix: play {} songs{}", songs.len(), if shuffle { ", shuffled" } else { "" }));
        let fx = self.queue.replace(songs, &name, &self.player, self.now_ms());
        if fx.is_empty() {
            self.mixes.note = Some("The services of these songs are switched off. Turn one on in Settings.".into());
            self.mixes_changed();
        }
        self.apply_queue(fx);
    }

    /// Opens or closes the "Add to a mix" list. Opening it asks the page on screen whether it is
    /// an album or playlist, to offer it as a new mix.
    pub fn set_mix_pick(&mut self, open: bool) {
        let was_up = Svc::ALL.into_iter().find(|s| self.up(*s));
        if open {
            self.close_likes();
            self.end_play_on();
            self.mixes.page = None;
            self.mixes.note = None;
            if let Some(s) = was_up {
                self.page_cmd(s, "pageInfo", None);
            }
        }
        self.mixes.pick = open;
        self.apply_visibility();
        self.push_mixes();
        self.push_state();
    }

    /// Reads the page offered in the list into a new mix. The page is on screen meanwhile.
    fn read_page(&mut self) {
        let Some((svc, title, total)) = self.mixes.page.take() else { return };
        if self.mixes.reading.is_some() {
            return;
        }
        let id = self.mixes.start_reading(svc, title, total);
        log(format!("mix: reading the songs of a {} page ({} listed)", svc.key(), total.map_or("unknown".into(), |t| t.to_string())));
        self.reading_since = Some(Instant::now());
        self.set_mix_pick(false);
        self.page_cmd(svc, "readPage", Some(json!({ "id": id })));
    }

    fn stop_reading(&mut self, why: &str) {
        if let Some(r) = self.mixes.reading.take() {
            log(format!("mix: reading stopped after {} songs: {why}", r.count));
            self.page_cmd(r.svc, "readStop", None);
            self.apply_visibility();
            self.push_state();
        }
    }

    /// A page that went away or hangs never answers: give up when nothing more comes in.
    fn check_reading(&mut self) {
        let (Some(r), Some(at)) = (&self.mixes.reading, self.reading_since) else { return };
        if at.elapsed().as_millis() >= READ_IDLE_MS {
            let label = r.svc.label();
            self.stop_reading("no answer");
            self.mixes.note = Some(format!("{label} did not answer, so no mix was made. Try again."));
            self.show_mixes();
        }
    }

    pub fn export_mix(&self, id: u32, path: &std::path::Path) -> bool {
        let Some(bytes) = self.mixes.export(id) else { return false };
        let r = std::fs::write(path, bytes);
        log(format!("mix: exported ({})", if r.is_ok() { "ok" } else { "failed" }));
        r.is_ok()
    }

    pub fn import_mix(&mut self, path: &std::path::Path) {
        let size = std::fs::metadata(path).map_or(0, |m| m.len());
        let bytes = if size <= mixes::MAX_FILE as u64 { std::fs::read(path).ok() } else { None };
        let r = bytes.map_or(Err("That file could not be read.".into()), |b| self.mixes.import(&b));
        log(format!("mix: import {}", if r.is_ok() { "ok" } else { "refused" }));
        if let Err(e) = r {
            self.mixes.note = Some(e);
        }
        self.show_mixes();
    }

    /// The user picked a file in Windows' own dialog.
    pub fn on_mix_file(&mut self, id: Option<u32>, path: PathBuf) {
        match id {
            Some(id) => {
                if !self.export_mix(id, &path) {
                    self.mixes.note = Some("Windows could not save the file there.".into());
                    self.push_mixes();
                }
            }
            None => self.import_mix(&path),
        }
    }

    /// The pages hold each song just before its end while something should follow it: a queued
    /// song, or the sleep timer set to the end of the song.
    fn sync_hold(&mut self) {
        let want = self.queue.wants_hold() || self.sleep.wants_hold();
        for svc in Svc::ALL {
            if self.hold_sent[svc.idx()] != Some(want) && self.player.get(svc).loaded {
                self.hold_sent[svc.idx()] = Some(want);
                self.page_cmd(svc, "hold", Some(json!({ "on": want })));
            }
        }
    }

    /// A page held its song at the end (or the song played out).
    fn on_ended(&mut self, svc: Svc) {
        if self.sleep.wants_hold() && self.player.owner() == Some(svc) {
            self.sleep = Sleep::Off;
            log("sleep timer: the song ended; staying paused");
            let fx = self.queue.rest();
            self.apply_queue(fx);
            self.push_state();
            return;
        }
        let fx = self.queue.ended(svc, &self.player, self.now_ms());
        self.apply_queue(fx);
    }

    fn check_sleep(&mut self) {
        let in_ad = self.player.owner().is_some_and(|o| self.player.in_ad(o));
        if self.sleep.due(self.now_ms(), in_ad) {
            self.sleep = Sleep::Off;
            match self.player.owner().filter(|o| self.player.get(*o).playing) {
                Some(o) => {
                    log(format!("sleep timer: pausing {}", o.key()));
                    self.page_cmd(o, "pause", None);
                }
                None => log("sleep timer: nothing was playing"),
            }
            let fx = self.queue.rest();
            self.apply_queue(fx);
            self.push_state();
        }
    }

    /// Duetport's window is out of sight: hidden to the tray, minimised or behind another window.
    fn out_of_sight(&self) -> bool {
        let h = self.window.hwnd();
        !winutil::is_visible(h) || winutil::is_minimized(h) || !winutil::is_foreground(h)
    }

    fn check_popup(&mut self) {
        let np = self.player.now_playing(self.now_ms());
        let allowed = self.settings.song_popup && self.mini.is_none() && self.out_of_sight();
        if self.popup.tick(np.as_ref(), allowed, self.now_ms())
            && let Some(n) = np
        {
            self.song_popup(&n);
        }
    }

    fn check_discord(&mut self) {
        if !self.discord.is_on() {
            return;
        }
        let np = self.player.now_playing(self.now_ms());
        let unix_ms = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
        match self.presence.tick(np.as_ref(), self.now_ms(), unix_ms) {
            Some(Update::Show(a)) => self.discord.show(a),
            Some(Update::Clear) => self.discord.show(Value::Null),
            None => {}
        }
    }

    fn song_popup(&mut self, n: &NowPlaying) {
        let Some(t) = n.track.as_ref() else { return };
        log(format!("song pop-up for {}", n.svc.key()));
        self.toaster.show(t.title.clone(), t.artist.clone(), n.svc.label(), t.artwork.clone());
    }

    // ---- commands to pages ------------------------------------------------------------------

    pub fn page_cmd(&self, svc: Svc, cmd: &str, arg: Option<Value>) {
        let Some(view) = self.view(svc) else { return };
        if matches!(cmd, "play" | "toggle" | "next" | "previous" | "pick" | "openPick" | "open") {
            if self.rolled.get().is_some_and(|(s, _)| s == svc) {
                self.rolled.set(None); // asked for: not the site's own doing
            }
            self.wake(svc);
        }
        let js = format!(
            "window.__duetport && window.__duetport.cmd({}, {})",
            serde_json::to_string(cmd).unwrap(),
            arg.unwrap_or(Value::Null)
        );
        let _ = view.evaluate_script(&js);
    }

    /// Lets a hidden page that has never played load its media: Chromium defers media loading
    /// in a hidden page until it is shown (or has played before), so a play from Home would sit
    /// at 0:00. The page is shown at 1 x 1 px in the content corner, which counts as shown.
    fn wake(&self, svc: Svc) {
        let i = svc.idx();
        let Some(view) = self.view(svc) else { return };
        if self.media_started[i].get() || self.waking[i].get().is_some() || views::is_visible(view) == Some(true) {
            return;
        }
        let size = self.window.inner_size();
        let c = main_layout(size.width, size.height, self.window.scale_factor()).content;
        let _ = view.set_bounds(views::rect(duetport_core::layout::Rect { x: c.x, y: c.y, w: 1, h: 1 }));
        let _ = view.set_visible(true);
        self.waking[i].set(Some(Instant::now()));
        log(format!("{} page shown at 1 px so its player can load", svc.key()));
    }

    /// Puts woken pages back once their media moves, or after WAKE_MS.
    fn check_wake(&self) {
        for svc in Svc::ALL {
            let i = svc.idx();
            let Some(at) = self.waking[i].get() else { continue };
            let started = self.media_started[i].get();
            if started || at.elapsed().as_millis() >= WAKE_MS {
                self.waking[i].set(None);
                log(format!("{} page hidden again after {} ms{}", svc.key(), at.elapsed().as_millis(), if started { " (its media moved)" } else { "" }));
                self.layout();
                self.apply_visibility();
            }
        }
    }

    /// play/pause/toggle/next/previous, aimed at the named service, else the one that owns the
    /// bar, else the one on screen.
    pub fn media(&mut self, cmd: &str, explicit: Option<Svc>) {
        // Next plays the next queued song while songs wait (not during an ad: that is the site's).
        if cmd == "next"
            && explicit.is_none_or(|s| self.player.owner().is_none_or(|o| o == s))
            && let Some(fx) = self.queue.next(&self.player, self.now_ms())
        {
            log("media next -> the queue");
            self.apply_queue(fx);
            return;
        }
        let target = self.player.target(explicit);
        let cmd = if cmd == "toggle" { self.player.toggle_cmd(target) } else { cmd };
        log(format!("media {cmd} -> {}", target.key()));
        if cmd == "pause" {
            self.queue.user_paused(target);
        }
        self.page_cmd(target, cmd, None);
    }

    fn apply(&mut self, fx: Vec<Effect>) {
        let mut changed = false;
        for e in fx {
            match e {
                Effect::Pause(s) => {
                    log(format!("pausing {} (another service started)", s.key()));
                    self.page_cmd(s, "pause", None);
                }
                Effect::SetMuted(s, m) => {
                    // A page that loads later gets its mute when it is ready.
                    if let Some(v) = self.view(s) {
                        let r = views::set_muted(v, m);
                        log(format!("mute {} = {m} ({})", s.key(), if r.is_ok() { "ok" } else { "failed" }));
                    }
                }
                Effect::Changed => changed = true,
            }
        }
        if changed {
            self.push_state();
        }
    }

    // ---- messages in ----------------------------------------------------------------------

    /// A service view's navigation ended. Cancelled ones and HTTP error pages change nothing.
    pub fn on_load(&mut self, svc: Svc, ok: bool, status: i32) {
        let failed = Player::load_failed(ok, status);
        if self.view(svc).is_none() {
            return;
        }
        if !ok && !failed {
            return;
        }
        if failed {
            log(format!("{} page did not load (web error {status})", svc.key()));
        }
        let fx = self.player.load_result(svc, !failed);
        if !fx.is_empty() {
            self.apply(fx);
            self.apply_visibility();
        }
    }

    pub fn on_page(&mut self, svc: Svc, source: &str, body: &str) {
        if self.view(svc).is_none() {
            // A last word from a service just switched off.
            return;
        }
        if !protocol::service_source_ok(source, &self.cfgs[svc.idx()]) {
            // Ad iframes and other documents can reach the channel; ignore them.
            return;
        }
        let Some((claimed, msg)) = protocol::parse_page(body) else { return };
        if claimed != svc {
            log(format!("ignored message claiming {} from the {} view", claimed.key(), svc.key()));
            return;
        }
        let msg = match msg {
            PageMsg::Results { id, outcome, done } => return self.on_results(svc, id, outcome, done),
            PageMsg::Picks { v, items } => return self.on_picks(svc, v, items),
            PageMsg::SkipSpot(at) => return self.on_skip_spot(svc, at),
            PageMsg::CannotPlay(link) => {
                log(format!("{} offers no Play for the song asked for", svc.key()));
                let fx = self.queue.refused(svc, &link, &self.player, self.now_ms());
                return self.apply_queue(fx);
            }
            PageMsg::LookResults { id, hits, done } => {
                if let Some(a) = self.elsewhere.answer(svc, id, &hits, done, self.now_ms()) {
                    self.on_answer(a);
                }
                return;
            }
            PageMsg::SkipLabel(text) => return self.skip.label[svc.idx()] = text,
            PageMsg::SkipReady => return self.on_skip_ready(svc),
            PageMsg::LikeMatches { id, outcome, done } => {
                let summary = match &outcome {
                    Ok(m) => format!("{} matches", m.len()),
                    Err(e) => format!("failed: {e}"),
                };
                if self.likes.answer(svc, id, outcome, done) {
                    if done {
                        log(format!("like {id}: {} lists {summary}", svc.key()));
                    }
                    self.push_state();
                }
                return;
            }
            PageMsg::LikeSaved { id, idx, ok } => {
                if self.likes.saved(svc, id, idx, ok) {
                    log(format!("like {id}: {} match {idx} {}", svc.key(), if ok { "is liked now" } else { "did not take the like" }));
                    self.like_next();
                    self.push_state();
                }
                return;
            }
            PageMsg::Ended { held, left, forced } => {
                log(format!(
                    "{} song ended ({})",
                    svc.key(),
                    if held { format!("held, {:.2} s before the end{}", left.unwrap_or(f64::NAN), if forced { ", media paused directly" } else { "" }) } else { "played out".into() }
                ));
                let wanted = self.sleep.wants_hold() || self.queue.wants_hold();
                self.on_ended(svc);
                let elsewhere = self.queue.now().is_none_or(|n| n.item.svc != svc);
                self.rolled.set((!held && wanted && elsewhere).then(|| (svc, Instant::now())));
                return;
            }
            PageMsg::QueueAdd { link, title, artist, art } => return self.add_song(NewItem { svc, link, title, artist, art }, "its page"),
            PageMsg::ListPage(p) => {
                if self.mixes.pick && self.player.shown == svc {
                    self.mixes.page = p.map(|(title, total)| (svc, title, total));
                    self.push_state();
                }
                return;
            }
            PageMsg::PageProgress { id, count } => {
                if let Some(r) = self.mixes.reading.as_mut().filter(|r| r.svc == svc && r.id == id) {
                    r.count = count;
                    self.reading_since = Some(Instant::now());
                    self.push_state();
                }
                return;
            }
            PageMsg::PageSongs { id, songs } => {
                if self.mixes.reading.as_ref().is_none_or(|r| r.svc != svc || r.id != id) {
                    return;
                }
                let (n, total) = (songs.songs.len(), songs.total);
                self.mixes.finish_reading(svc, id, songs);
                log(format!("mix: read {n} songs of {} from {}", total.map_or("?".into(), |t| t.to_string()), svc.key()));
                return self.show_mixes();
            }
            PageMsg::Lyrics { title, artist, found } => {
                // The song may have changed since the last tick.
                self.sync_lyrics();
                if self.lyrics.page(svc, &title, &artist, found) {
                    let (n, timed) = self.lyrics.counts();
                    log(format!("lyrics: {} says {} ({n} lines{})", svc.key(), self.lyrics.status().key(), if timed { ", timed" } else { "" }));
                    self.push_lyrics();
                }
                return;
            }
            PageMsg::UserPause => return self.queue.user_paused(svc),
            PageMsg::SearchKey => {
                self.show_main();
                return self.set_home_open(true);
            }
            m => m,
        };
        // Starts and stops go to the log with the position: how long a start or a hand-off takes.
        if let PageMsg::Playback { playing, t, .. } = &msg
            && *playing != self.player.get(svc).playing
        {
            log(format!("{} {} at {:.2} s", svc.key(), if *playing { "plays" } else { "stops" }, t.unwrap_or(f64::NAN)));
        }
        if matches!(msg, PageMsg::Playback { playing: true, .. })
            && self.rolled.get().is_some_and(|(s, at)| s == svc && at.elapsed().as_millis() < ROLL_MS)
        {
            log(format!("{} went on with a song of its own; pausing it", svc.key()));
            return self.page_cmd(svc, "pause", None);
        }
        match &msg {
            PageMsg::Ready => self.media_started[svc.idx()].set(false),
            PageMsg::Playback { playing: true, t: Some(t), .. } if *t > 0.2 => self.media_started[svc.idx()].set(true),
            _ => {}
        }
        // Ad state changes go to the log (no titles): how ads and Skip ad behave on the real sites.
        match msg {
            PageMsg::AdHint(on) => log(format!("{} ad hint {}", svc.key(), if on { "on" } else { "off" })),
            PageMsg::AdSkippable(true) => {
                log(format!("{} ad offers its Skip button", svc.key()));
                // It plays, so its player has loaded: a page still held at 1 px for that gets its
                // full size back, else its Skip button has no place to be shown from.
                self.media_started[svc.idx()].set(true);
                self.check_wake();
            }
            PageMsg::Liked(v) if v != self.player.get(svc).liked => log(format!("{} playing song liked: {}", svc.key(), v.map_or("unknown", |l| if l { "yes" } else { "no" }))),
            _ => {}
        }
        if msg == PageMsg::Ready {
            log(format!("{} page ready {} at {} ms", svc.key(), redact(source), self.now_ms()));
            // A new document: it needs the hold again.
            self.hold_sent[svc.idx()] = None;
            self.lyrics.page_reset(svc);
            if !self.ready_logged[svc.idx()] {
                self.ready_logged[svc.idx()] = true;
                log(format!("startup: {} first ready at {} ms", svc.key(), self.now_ms()));
            }
            // Mute survives reloads on our side; re-apply it to the new document's view.
            let m = self.player.get(svc).muted;
            if let Some(view) = self.view(svc) {
                let _ = views::set_muted(view, m);
            }
            if self.mixes.adding().is_some() {
                self.sync_adding();
            }
            // A lookup there is asked again as well.
            self.elsewhere.interrupted(svc);
            if let Some(d) = self.search.again(svc, self.now_ms()) {
                log(format!("search {}: asked again, {} has a new page", d.id, svc.key()));
                self.send_searches(vec![d]);
            }
            // So does the volume (the new document starts at full).
            let v = self.settings.volume(svc);
            if v != 1.0 {
                self.page_cmd(svc, "volume", Some(json!({ "v": v })));
            }
        }
        let was_failed = self.player.get(svc).load_failed;
        let fx = self.player.page(svc, msg, self.now_ms());
        self.apply(fx);
        // A page that failed to load and then loaded (Try again) is shown again. Its own ready
        // message can arrive before WebView2's load-finished event, so check here too.
        if was_failed && !self.player.get(svc).load_failed {
            self.apply_visibility();
        }
    }

    pub fn on_own_page(&mut self, source: &str, body: &str, from_mini: bool, target: &EventLoopWindowTarget<UserEvent>) {
        if !protocol::frame_source_ok(source) {
            return;
        }
        let Some(cmd) = protocol::parse_frame(body) else { return };
        self.handle(cmd, from_mini, target);
    }

    pub fn handle(&mut self, cmd: FrameCmd, from_mini: bool, target: &EventLoopWindowTarget<UserEvent>) {
        match cmd {
            FrameCmd::Ready => {
                if from_mini {
                    if let Some(m) = &mut self.mini {
                        m.ready = true;
                    }
                } else {
                    self.frame_ready = true;
                    if !self.ready_logged[Svc::COUNT] {
                        self.ready_logged[Svc::COUNT] = true;
                        log(format!("startup: frame ready at {} ms", self.now_ms()));
                    }
                    self.push_home();
                    self.push_mixes();
                    self.push_lyrics();
                }
                self.push_state();
            }
            FrameCmd::Show(s) => self.show(s),
            FrameCmd::Play(s) => self.media("play", s),
            FrameCmd::Pause(s) => self.media("pause", s),
            FrameCmd::Toggle(s) => self.media("toggle", s),
            FrameCmd::Next(s) => self.media("next", s),
            FrameCmd::Previous(s) => self.media("previous", s),
            FrameCmd::Mute(s) => {
                let fx = self.player.toggle_user_mute(s);
                self.apply(fx);
            }
            FrameCmd::Volume { svc, v } => {
                if self.settings.set_volume(svc, v) {
                    let v = self.settings.volume(svc);
                    self.page_cmd(svc, "volume", Some(json!({ "v": v })));
                    self.settings_dirty = true;
                }
                // Turning the volume up on a muted service unmutes it, as on any player.
                if v > 0.0 && self.player.get(svc).user_muted {
                    let fx = self.player.toggle_user_mute(svc);
                    self.apply(fx);
                }
                self.push_state();
            }
            FrameCmd::Home(s) => {
                if let Some(v) = self.view(s) {
                    let _ = v.load_url(&self.cfgs[s.idx()].url);
                }
                log(format!("reload {}", s.key()));
                self.show(s);
            }
            FrameCmd::Service { svc, on } => self.set_service(svc, on),
            FrameCmd::Setting { name, value } => self.set_setting(&name, value),
            FrameCmd::SettingsPanel(open) => {
                self.settings_open = open;
                if open {
                    self.close_likes();
                    self.mixes.pick = false;
                }
                if open && self.search.open {
                    self.search.open = false;
                    self.push_search();
                }
                self.apply_visibility();
                self.push_state();
            }
            FrameCmd::HomePanel(open) => self.set_home_open(open),
            FrameCmd::Seek(t) => {
                if let Some(n) = self.player.now_playing(self.now_ms()).filter(|n| n.can_seek) {
                    let t = n.duration.map_or(t, |d| t.min(d));
                    self.page_cmd(n.svc, "seek", Some(json!({ "t": t })));
                }
            }
            FrameCmd::SkipAd(s) => {
                // Only ever on the user's click, and only when the service offers a Skip button.
                let target = self.player.target(s);
                let shown = !self.panel_open() && self.player.shown == target;
                if !self.player.can_skip_ad(target) {
                    log(format!("skip ad: {} offers no skip now", target.key()));
                } else if self.skip.reach.get() || (self.skip_place().is_some_and(|p| p.0 == target && p.2) && self.at_skip()) {
                    // Pressed before the site's own button got there: it is there for the next press.
                    log("skip ad: pressed just before the button was in place");
                    self.on_skip_reach();
                } else if self.skip_pointed == Some(target) && shown {
                    self.point_at_skip(target);
                } else if self.skip_pressed.is_none_or(|(s, _)| s != target) {
                    // Pressed again meanwhile, the first press still counts: the wait never restarts.
                    log(format!("skip ad -> {} (its own Skip button)", target.key()));
                    self.page_cmd(target, "skipAd", None);
                    self.skip_pressed = Some((target, Instant::now()));
                }
            }
            FrameCmd::Replay { svc, link } => {
                log(format!("home: play a recent {} track again", svc.key()));
                match self.song_of(&SongRef::Recent { svc, link: link.clone() }) {
                    // Started like a queued song, so one that does not start is noticed.
                    Some(song) => {
                        self.elsewhere.forget_note();
                        let fx = self.queue.play_song(song, &self.player, self.now_ms());
                        self.apply_queue(fx);
                    }
                    None => self.page_cmd(svc, "open", Some(json!({ "link": link }))),
                }
            }
            FrameCmd::OpenPick { svc, id, idx } => self.open_pick(svc, id, idx),
            FrameCmd::ClearHistory => {
                let n = self.history.len();
                self.history.clear();
                self.save_history();
                log(format!("history cleared ({n} plays)"));
                self.push_home();
            }
            FrameCmd::Search(q) => self.start_search(q, false),
            FrameCmd::SearchNow(q) => self.start_search(q, true),
            FrameCmd::Pick { svc, id, idx } => self.pick(svc, id, idx),
            FrameCmd::Like { svc, q } => {
                // The list for another service opens in the main window.
                let other = self.player.now_playing(self.now_ms()).is_some_and(|n| n.svc != svc);
                if from_mini && other {
                    self.show_main();
                }
                self.like(svc, q);
            }
            FrameCmd::LikeSong { svc, from, title, artist, q } => self.like_song(svc, from, &title, &artist, q),
            FrameCmd::LikePick { id, idx } => self.like_pick(id, idx),
            FrameCmd::LikeClose => {
                if self.close_likes() {
                    self.apply_visibility();
                    self.push_state();
                }
            }
            FrameCmd::Mini(open) => {
                if open {
                    self.open_mini(target);
                } else {
                    self.close_mini();
                }
            }
            FrameCmd::Expand => {
                self.show_main();
            }
            FrameCmd::SkipRoom(at) => self.on_skip_room(from_mini, at),
            FrameCmd::SkipReach => self.on_skip_reach(),
            FrameCmd::Drag => {
                if let Some(m) = &self.mini {
                    let _ = m.window.drag_window();
                }
            }
            FrameCmd::QueuePanel(open) => self.set_side(open, self.lyrics.open && !open),
            FrameCmd::LyricsPanel(open) => self.set_side(self.queue.open && !open, open),
            FrameCmd::LyricJump { v, i } => {
                if let Some((svc, i)) = self.lyrics.jump(v, i) {
                    self.page_cmd(svc, "lyricJump", Some(json!({ "i": i })));
                }
            }
            FrameCmd::QueueAdd { svc, id, idx } => {
                let Some(hit) = self.search.hit(svc, id, idx) else {
                    log("queue: that result is no longer current");
                    return;
                };
                let Some(link) = hit.link.clone() else {
                    log("queue: that result has no song link");
                    return;
                };
                // A YouTube Music subtitle reads "Artist · Album · 3:12": the artist is the first part.
                let artist = hit.subtitle.split(" · ").next().unwrap_or("").to_string();
                let n = NewItem { svc, link, title: hit.title.clone(), artist, art: hit.art.clone() };
                self.add_song(n, "search");
            }
            FrameCmd::QueueAddPlaying => {
                match self.playing_song() {
                    Some(n) => self.add_song(n, "the player"),
                    None => log("queue: the playing song has no link to add"),
                }
            }
            FrameCmd::QueuePlay(id) => {
                let fx = self.queue.play_now(id, &self.player, self.now_ms());
                self.apply_queue(fx);
            }
            FrameCmd::QueueRemove(id) => {
                let fx = self.queue.remove(id);
                self.apply_queue(fx);
            }
            FrameCmd::QueueMove { id, to } => {
                let fx = self.queue.move_to(id, to);
                self.apply_queue(fx);
            }
            FrameCmd::QueueShuffle => {
                let fx = self.queue.shuffle(Self::seed());
                self.apply_queue(fx);
            }
            FrameCmd::QueueClear => {
                let fx = self.queue.clear();
                log("queue: cleared");
                self.apply_queue(fx);
            }
            FrameCmd::QueueRestore => {
                let fx = self.queue.restore();
                self.apply_queue(fx);
            }
            FrameCmd::PlayOn(r) => self.play_on(r),
            FrameCmd::PlayOnIn(svc) => self.play_on_in(svc),
            FrameCmd::PlayOnPick(n) => {
                if let Some(song) = self.elsewhere.pick(n) {
                    self.step_back();
                    self.play_other(song);
                }
            }
            FrameCmd::PlayOnShow => {
                self.close_likes();
                self.mixes.pick = false;
                self.play_on_row = None;
                self.elsewhere.show_offer();
                self.apply_visibility();
                self.push_state();
            }
            FrameCmd::PlayOnClose => self.close_play_on(),
            FrameCmd::PlayOnUndo => {
                self.elsewhere.forget_note();
                if let Some(((own, other), fx)) = self.queue.undo_move(&self.player, self.now_ms()) {
                    log("elsewhere: undone by the user");
                    self.elsewhere.refuse(&own, &other);
                    self.apply_queue(fx);
                }
                self.push_state();
            }
            FrameCmd::MixNew { name, from } => {
                let songs = match from {
                    MixFrom::Nothing => Vec::new(),
                    MixFrom::Queue => self.queue.songs(),
                    MixFrom::Playing => self.playing_song().into_iter().collect(),
                };
                let n = songs.len();
                let id = self.mixes.create(&name, songs);
                log(format!("mix: new from {from:?}, {n} songs{}", if id.is_none() { ": too many mixes" } else { "" }));
                if from == MixFrom::Playing && id.is_some() {
                    // Made from the list over the page: stay there, it shows the song is in.
                    return self.mixes_changed();
                }
                if id.is_some() {
                    self.mixes.set_open(id);
                }
                self.show_mixes();
            }
            FrameCmd::MixOpen(id) => {
                self.mixes.set_open(id);
                self.push_mixes();
            }
            FrameCmd::MixRename { id, name } => {
                if self.mixes.rename(id, &name) {
                    self.sync_adding();
                }
                self.mixes_changed();
            }
            FrameCmd::MixDelete(id) => {
                let was = self.mixes.adding();
                if self.mixes.delete(id) {
                    log(format!("mix: deleted ({} left)", self.mixes.list().len()));
                    if was != self.mixes.adding() {
                        self.sync_adding();
                    }
                    self.mixes_changed();
                }
            }
            FrameCmd::MixPlay { id, song, shuffle } => self.play_mix(id, song, shuffle),
            FrameCmd::MixQueue(id) => {
                let songs = self.mixes.songs(id, None);
                let n = self.queue.add_many(songs);
                log(format!("queue: added {n} songs of a mix ({} waiting)", self.queue.items().len()));
                self.save_queue();
                self.push_state();
            }
            FrameCmd::MixRemove { id, song } => {
                if self.mixes.remove(id, song) {
                    self.mixes_changed();
                }
            }
            FrameCmd::MixMove { id, song, to } => {
                if self.mixes.move_to(id, song, to) {
                    self.mixes_changed();
                }
            }
            FrameCmd::MixAddPlaying(id) => match self.playing_song() {
                Some(n) => {
                    self.mix_add(id, n, "the player");
                }
                None => log("mix: the playing song has no link to add"),
            },
            FrameCmd::MixAdding(id) => {
                self.mixes.set_adding(id);
                log(format!("mix: every + adds to {}", if self.mixes.adding().is_some() { "a mix" } else { "the queue" }));
                self.sync_adding();
                self.push_state();
            }
            FrameCmd::MixPick(open) => {
                if open && from_mini {
                    self.show_main();
                }
                self.set_mix_pick(open);
            }
            FrameCmd::MixFromPage => self.read_page(),
            FrameCmd::MixReadStop => self.stop_reading("by the user"),
            FrameCmd::MixExport(id) => {
                if let Some(m) = self.mixes.get(id) {
                    crate::filedialog::save(self.window.hwnd(), &m.name, id, self.proxy.clone());
                }
            }
            FrameCmd::MixImport => crate::filedialog::open(self.window.hwnd(), self.proxy.clone()),
            FrameCmd::Sleep(set) => {
                self.sleep = Sleep::set(set, self.now_ms());
                log(format!("sleep timer: {set:?}"));
                self.push_state();
            }
            FrameCmd::UpdateResult(body) => {
                self.settings.last_update_check = Some(unix_now());
                self.save_settings();
                self.update_due = false;
                self.update = update::newer_release(VERSION, &body);
                log(format!("update check: {}", self.update.as_ref().map(|r| r.version.as_str()).unwrap_or("up to date or unavailable")));
                self.push_state();
            }
            FrameCmd::OpenUpdate => {
                let url = self.update.as_ref().map(|r| r.url.clone()).unwrap_or_else(|| update::RELEASES_PAGE.into());
                winutil::open_url(&url);
            }
            FrameCmd::Quit => self.quit = true,
        }
    }

    pub fn set_setting(&mut self, name: &str, value: bool) {
        if !self.settings.set_flag(name, value) {
            return;
        }
        log(format!("setting {name} = {value}"));
        match name {
            "theme" => Svc::ALL.into_iter().for_each(|s| self.page_cmd(s, "theme", Some(json!(value)))),
            "adMute" => {
                let fx = self.player.set_ad_mute(value);
                self.apply(fx);
            }
            "elsewhere" => self.sync_look(),
            "discord" => {
                self.presence = Presence::default();
                self.discord.set_on(value);
            }
            "miniOnTop" => {
                if let Some(m) = &self.mini {
                    m.window.set_always_on_top(value);
                }
            }
            "updateCheck" => self.update_due = value && update::check_due(self.settings.last_update_check, unix_now()),
            "history" => {
                if !value {
                    self.history.end();
                    self.save_history();
                }
                self.push_home();
            }
            _ => {}
        }
        self.save_settings();
        self.push_state();
    }

    pub fn on_smtc(&mut self, button: &'static str) {
        log(format!("media key {button}"));
        self.media(button, None);
    }

    pub fn on_tray(&mut self, a: TrayAction, target: &EventLoopWindowTarget<UserEvent>) {
        match a {
            TrayAction::Toggle => self.media("toggle", None),
            TrayAction::Next => self.media("next", None),
            TrayAction::Previous => self.media("previous", None),
            TrayAction::Show => self.show_main(),
            TrayAction::Mini => self.open_mini(target),
            TrayAction::Quit => self.quit = true,
        }
    }

    // ---- mini player ------------------------------------------------------------------------

    pub fn open_mini(&mut self, target: &EventLoopWindowTarget<UserEvent>) {
        if let Some(m) = &self.mini {
            m.window.set_visible(true);
            m.window.set_focus();
            return;
        }
        let mut b = WindowBuilder::new()
            .with_title("Duetport mini player")
            .with_inner_size(LogicalSize::new(440.0, 78.0))
            .with_resizable(false)
            .with_decorations(false)
            .with_always_on_top(self.settings.mini_on_top)
            .with_skip_taskbar(true)
            .with_visible(false);
        if let Some(i) = &self.window_icon {
            b = b.with_window_icon(Some(i.clone()));
        }
        let window = match b.build(target) {
            Ok(w) => w,
            Err(e) => {
                log(format!("mini player window failed: {e}"));
                return;
            }
        };
        // Bottom right of the work area of the monitor the main window is on.
        if let Some((_, _, right, bottom)) = winutil::work_area(self.window.hwnd()) {
            let s = window.outer_size();
            let margin = (16.0 * window.scale_factor()) as i32;
            window.set_outer_position(PhysicalPosition::new(right - s.width as i32 - margin, bottom - s.height as i32 - margin));
        }
        match views::build_mini(&window, self.env.clone(), &self.proxy, self.fixture) {
            Ok(view) => {
                window.set_visible(true);
                views::notify_moved(&view);
                self.mini = Some(Mini { window, view, ready: false });
                log("mini player open");
            }
            Err(e) => log(format!("mini player view failed: {e}")),
        }
        self.push_state();
    }

    pub fn close_mini(&mut self) {
        if self.skip.shown.get().is_some_and(|s| s.place == crate::skip::Place::Mini) {
            self.take_back_skip();
        }
        self.skip.forget_mini();
        if self.mini.take().is_some() {
            log("mini player closed");
        }
        self.push_state();
    }

    pub fn mini_window_id(&self) -> Option<WindowId> {
        self.mini.as_ref().map(|m| m.window.id())
    }

    pub fn mini_resized(&self) {
        if let Some(m) = &self.mini {
            let size = m.window.inner_size();
            let _ = m.view.set_bounds(wry::Rect { position: PhysicalPosition::new(0, 0).into(), size: size.into() });
            views::notify_moved(&m.view);
        }
    }

    pub fn mini_moved(&self) {
        if let Some(m) = &self.mini {
            views::notify_moved(&m.view);
        }
    }

    // ---- settings ----------------------------------------------------------------------------

    pub fn save_settings(&self) {
        if let Err(e) = self.settings.save(&self.settings_path) {
            log(format!("settings not saved: {e}"));
        }
    }

    /// Remembers the main window's place for next time (not when minimised or hidden).
    pub fn remember_bounds(&mut self) {
        if self.window.is_minimized() || !self.window.is_visible() {
            return;
        }
        let maximized = self.window.is_maximized();
        if maximized {
            if let Some(w) = &mut self.settings.window {
                w.maximized = true;
            }
            return;
        }
        if let Ok(pos) = self.window.outer_position() {
            let size = self.window.inner_size();
            self.settings.window = Some(WindowBounds { x: pos.x, y: pos.y, w: size.width, h: size.height, maximized: false });
        }
    }
}
