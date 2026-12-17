//! The running app: window, views, playback state and everything that reacts to it.

use crate::{
    UserEvent,
    log::{log, redact},
    smtc::Smtc,
    tray::{Tray, TrayAction},
    views, winutil,
};
use duetport_core::{
    ServiceConfig, Svc,
    layout::main_layout,
    protocol::{self, FrameCmd, PageMsg},
    search::Search,
    settings::{Settings, WindowBounds},
    state::{Effect, Player},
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
    pub views: [WebView; 2],
    pub cfgs: [ServiceConfig; 2],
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
    pub ready_logged: [bool; 3],
    pub last_timeline: Instant,
    pub last_slow_tick: Instant,
    pub fixture: bool,
    pub search: Search,
}

fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

impl App {
    pub fn now_ms(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }

    pub fn view(&self, s: Svc) -> &WebView {
        &self.views[s.idx()]
    }

    // ---- layout and visibility --------------------------------------------------------------

    pub fn layout(&self) {
        let size = self.window.inner_size();
        let l = main_layout(size.width, size.height, self.window.scale_factor());
        let _ = self.frame.set_bounds(views::rect(l.frame));
        for v in &self.views {
            let _ = v.set_bounds(views::rect(l.content));
        }
        self.notify_moved();
    }

    pub fn notify_moved(&self) {
        views::notify_moved(&self.frame);
        self.views.iter().for_each(views::notify_moved);
    }

    /// A panel (settings or search) covers the content area; otherwise the chosen service shows.
    fn panel_open(&self) -> bool {
        self.settings_open || self.search.open
    }

    fn apply_visibility(&self) {
        for svc in Svc::ALL {
            let _ = self.view(svc).set_visible(!self.panel_open() && svc == self.player.shown);
        }
        self.notify_moved();
    }

    pub fn show(&mut self, svc: Svc) {
        self.player.shown = svc;
        self.settings_open = false;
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
        o.insert("searchOpen".into(), json!(self.search.open));
        o.insert("miniOpen".into(), json!(self.mini.is_some()));
        o.insert(
            "settings".into(),
            json!({
                "theme": self.settings.theme,
                "adMute": self.settings.ad_mute,
                "updateCheck": self.settings.update_check,
                "closeToTray": self.settings.close_to_tray,
                "miniOnTop": self.settings.mini_on_top,
            }),
        );
        o.insert("update".into(), self.update.as_ref().map(|r| json!({ "version": r.version, "url": r.url })).unwrap_or(Value::Null));
        o.insert("updateDue".into(), json!(self.update_due));
        o.insert("updateApi".into(), json!(update::RELEASES_API));
        s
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
        if let Some(t) = &mut self.tray {
            let tip = match &np {
                Some(n) => {
                    let title = n.track.as_ref().map(|t| t.title.as_str()).unwrap_or("");
                    format!("Duetport: {}{}", if n.playing { "" } else { "paused, " }, if title.is_empty() { n.svc.label() } else { title })
                }
                None => "Duetport".into(),
            };
            t.update(np.as_ref().is_some_and(|n| n.playing), np.as_ref().is_some_and(|n| n.can_next), np.as_ref().is_some_and(|n| n.can_previous), &tip);
        }
    }

    fn update_smtc(&mut self, force_timeline: bool) {
        let now = self.now_ms();
        let np = self.player.now_playing(now);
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
                let _ = smtc.set_buttons(n.can_next, n.can_previous);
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

    /// Called every 250 ms (200 ms in the self-test).
    pub fn tick(&mut self) {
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
        if self.last_slow_tick.elapsed().as_millis() < 950 {
            return;
        }
        self.last_slow_tick = Instant::now();
        if self.player.now_playing(self.now_ms()).is_some_and(|n| n.playing) {
            self.update_smtc(false);
        }
        #[cfg(debug_assertions)]
        self.dev_probe();
    }

    /// Debug builds only: runs `<data>/probe-<ytm|spotify|frame>.js` in that page once and writes
    /// the result to `probe-<name>.out.json`, for looking at a real page while adapting to it.
    #[cfg(debug_assertions)]
    fn dev_probe(&self) {
        let pages = [("ytm", self.view(Svc::Ytm)), ("spotify", self.view(Svc::Spotify)), ("frame", &self.frame)];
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

    // ---- search ----------------------------------------------------------------------------

    pub fn set_search_open(&mut self, open: bool) {
        self.search.open = open;
        if open {
            self.settings_open = false;
            let _ = self.frame.focus();
        }
        self.apply_visibility();
        self.push_state();
        self.push_search();
    }

    /// Runs `q` in both services. The query itself is not logged.
    pub fn start_search(&mut self, q: String, now: bool) {
        if !self.search.open {
            self.set_search_open(true);
        }
        let sends = self.search.start(q, now, self.now_ms());
        self.send_searches(sends);
        self.push_search();
    }

    /// Sends searches to the pages. Logs only the query's length, never the query.
    fn send_searches(&self, sends: Vec<duetport_core::search::Dispatch>) {
        for d in sends {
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

    // ---- commands to pages ------------------------------------------------------------------

    pub fn page_cmd(&self, svc: Svc, cmd: &str, arg: Option<Value>) {
        let js = format!(
            "window.__duetport && window.__duetport.cmd({}, {})",
            serde_json::to_string(cmd).unwrap(),
            arg.unwrap_or(Value::Null)
        );
        let _ = self.view(svc).evaluate_script(&js);
    }

    /// play/pause/toggle/next/previous, aimed at the named service, else the one that owns the
    /// bar, else the one on screen.
    pub fn media(&mut self, cmd: &str, explicit: Option<Svc>) {
        let target = self.player.target(explicit);
        let cmd = if cmd == "toggle" { self.player.toggle_cmd(target) } else { cmd };
        log(format!("media {cmd} -> {}", target.key()));
        self.page_cmd(target, cmd, None);
    }

    fn apply(&mut self, fx: Vec<Effect>) {
        let mut changed = false;
        for e in fx {
            match e {
                Effect::Pause(s) => {
                    log(format!("pausing {} (the other service started)", s.key()));
                    self.page_cmd(s, "pause", None);
                }
                Effect::SetMuted(s, m) => {
                    let r = views::set_muted(self.view(s), m);
                    log(format!("mute {} = {m} ({})", s.key(), if r.is_ok() { "ok" } else { "failed" }));
                }
                Effect::Changed => changed = true,
            }
        }
        if changed {
            self.push_state();
        }
    }

    // ---- messages in ----------------------------------------------------------------------

    pub fn on_page(&mut self, svc: Svc, source: &str, body: &str) {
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
            PageMsg::SearchKey => {
                self.show_main();
                return self.set_search_open(true);
            }
            m => m,
        };
        if msg == PageMsg::Ready {
            log(format!("{} page ready {} at {} ms", svc.key(), redact(source), self.now_ms()));
            if !self.ready_logged[svc.idx()] {
                self.ready_logged[svc.idx()] = true;
                log(format!("startup: {} first ready at {} ms", svc.key(), self.now_ms()));
            }
            // Mute survives reloads on our side; re-apply it to the new document's view.
            let m = self.player.get(svc).muted;
            let _ = views::set_muted(self.view(svc), m);
        }
        let fx = self.player.page(svc, msg, self.now_ms());
        self.apply(fx);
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
                    if !self.ready_logged[2] {
                        self.ready_logged[2] = true;
                        log(format!("startup: frame ready at {} ms", self.now_ms()));
                    }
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
            FrameCmd::Home(s) => {
                let _ = self.view(s).load_url(&self.cfgs[s.idx()].url);
                log(format!("reload {}", s.key()));
                self.show(s);
            }
            FrameCmd::Setting { name, value } => self.set_setting(&name, value),
            FrameCmd::SettingsPanel(open) => {
                self.settings_open = open;
                if open && self.search.open {
                    self.search.open = false;
                    self.push_search();
                }
                self.apply_visibility();
                self.push_state();
            }
            FrameCmd::SearchPanel(open) => self.set_search_open(open),
            FrameCmd::Search(q) => self.start_search(q, false),
            FrameCmd::SearchNow(q) => self.start_search(q, true),
            FrameCmd::Pick { svc, id, idx } => self.pick(svc, id, idx),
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
            FrameCmd::Drag => {
                if let Some(m) = &self.mini {
                    let _ = m.window.drag_window();
                }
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
            "miniOnTop" => {
                if let Some(m) = &self.mini {
                    m.window.set_always_on_top(value);
                }
            }
            "updateCheck" => self.update_due = value && update::check_due(self.settings.last_update_check, unix_now()),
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
            .with_inner_size(LogicalSize::new(400.0, 78.0))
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
