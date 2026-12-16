//! Duetport spike: one window, a toolbar view and two service views sharing one WebView2
//! environment. Logs Media Session data, DRM requests, audio state, visibility and media
//! control presses to `logs/spike-<time>.log` so the go/no-go table can be filled in.
//!
//! Flags:
//!   --keep-webview-media-keys   leave WebView2's own media-controls integration on (baseline)
//!   --aumid                     set an AppUserModelID at start (see what Windows shows)
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod smtc;

use std::{
    fs::{self, File},
    io::Write,
    path::PathBuf,
    sync::{Mutex, OnceLock},
    time::Instant,
};

use serde_json::Value;
use tao::{
    event::{Event, StartCause, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    platform::windows::WindowExtWindows,
    window::{Window, WindowBuilder},
};
use tray_icon::{
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{Menu, MenuEvent, MenuId, MenuItem},
};
use webview2_com::{
    IsDocumentPlayingAudioChangedEventHandler,
    Microsoft::Web::WebView2::Win32::ICoreWebView2_8,
};
use windows_core::Interface;
use wry::{
    NewWindowResponse, PageLoadEvent, Rect, WebContext, WebView, WebViewBuilder,
    WebViewBuilderExtWindows, WebViewExtWindows,
    dpi::{PhysicalPosition, PhysicalSize},
};

const BAR_H: f64 = 44.0;
const ADAPTER: &str = include_str!("adapter.js");
const FRAME: &str = include_str!("frame.html");

// ---- logging ------------------------------------------------------------------------------

static LOG: OnceLock<Mutex<(File, Instant)>> = OnceLock::new();

fn log(msg: impl AsRef<str>) {
    let msg = msg.as_ref();
    if let Some(m) = LOG.get() {
        if let Ok(mut g) = m.lock() {
            let el = g.1.elapsed().as_secs_f64();
            let line = format!(
                "{} +{:>9.2}s {}\n",
                chrono::Local::now().format("%H:%M:%S%.3f"),
                el,
                msg
            );
            let _ = g.0.write_all(line.as_bytes());
            let _ = g.0.flush();
            #[cfg(debug_assertions)]
            eprint!("{line}");
        }
    }
}

fn repo_dir() -> PathBuf {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let c = fs::canonicalize(&p).unwrap_or(p);
    // canonicalize returns a verbatim `\\?\` path on Windows. WebView2's network process
    // cannot open its cookie database under such a path and silently keeps cookies in
    // memory only, so every sign-in is lost on exit. Strip the prefix.
    let s = c.to_string_lossy().into_owned();
    match s.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC") => PathBuf::from(rest),
        _ => c,
    }
}

// ---- services -----------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Svc {
    Ytm,
    Spotify,
}

impl Svc {
    const ALL: [Svc; 2] = [Svc::Ytm, Svc::Spotify];
    fn idx(self) -> usize {
        self as usize
    }
    fn key(self) -> &'static str {
        match self {
            Svc::Ytm => "ytm",
            Svc::Spotify => "spotify",
        }
    }
    fn label(self) -> &'static str {
        match self {
            Svc::Ytm => "YTM",
            Svc::Spotify => "Spotify",
        }
    }
    fn from_key(k: &str) -> Option<Svc> {
        Svc::ALL.into_iter().find(|s| s.key() == k)
    }
    fn url(self) -> &'static str {
        match self {
            Svc::Ytm => "https://music.youtube.com/",
            Svc::Spotify => "https://open.spotify.com/",
        }
    }
    fn hosts(self) -> &'static [&'static str] {
        match self {
            Svc::Ytm => &["music.youtube.com"],
            Svc::Spotify => &["open.spotify.com"],
        }
    }
    /// Hosts that may open a popup window (sign-in flows).
    fn popup_hosts(self) -> &'static [&'static str] {
        match self {
            Svc::Ytm => &[
                "accounts.google.com",
                "accounts.youtube.com",
                "consent.youtube.com",
                "consent.google.com",
            ],
            Svc::Spotify => &[
                "accounts.spotify.com",
                "challenge.spotify.com",
                "www.spotify.com",
            ],
        }
    }
}

/// Host of an https URL, or None for any other scheme.
fn https_host(url: &str) -> Option<&str> {
    let rest = url.strip_prefix("https://")?;
    let end = rest.find(['/', '?', '#', ':']).unwrap_or(rest.len());
    Some(&rest[..end])
}

/// scheme://host/path without query or fragment (never log tokens from sign-in URLs).
fn redact(url: &str) -> &str {
    let end = url.find(['?', '#']).unwrap_or(url.len());
    &url[..end]
}

// ---- events -------------------------------------------------------------------------------

#[derive(Debug)]
enum UserEvent {
    Frame(String),
    Page { svc: Svc, source: String, body: String },
    Audio { svc: Svc, playing: bool },
    Smtc(&'static str),
    Menu(MenuId),
    TrayClick,
}

#[derive(Default, Clone)]
struct NowPlaying {
    title: String,
    artist: String,
    art: Option<String>,
    playing: bool,
    audible: bool,
    duration: Option<f64>,
    position: Option<f64>,
}

struct App {
    window: Window,
    frame: WebView,
    views: Vec<WebView>,
    shown: Option<Svc>,
    muted: [bool; 2],
    now: [NowPlaying; 2],
    owner: Option<Svc>,
    smtc: Option<smtc::Smtc>,
    tray: Option<TrayIcon>,
    show_id: MenuId,
    quit_id: MenuId,
    marks: u32,
    smtc_meta_key: String,
}

impl App {
    fn view(&self, s: Svc) -> &WebView {
        &self.views[s.idx()]
    }

    fn layout(&self) {
        let size = self.window.inner_size();
        let scale = self.window.scale_factor();
        let bar = (BAR_H * scale).round() as u32;
        let _ = self.frame.set_bounds(Rect {
            position: PhysicalPosition::new(0, 0).into(),
            size: PhysicalSize::new(size.width, bar).into(),
        });
        for v in &self.views {
            let _ = v.set_bounds(Rect {
                position: PhysicalPosition::new(0, bar as i32).into(),
                size: PhysicalSize::new(size.width, size.height.saturating_sub(bar)).into(),
            });
        }
    }

    /// wry only forwards parent-window moves to WebView2 for top-level views, not child
    /// views. Without this, WebView2's composition window stays at its old screen position
    /// and the page renders offset by the window's distance from the screen corner.
    fn notify_moved(&self) {
        unsafe {
            let _ = self.frame.controller().NotifyParentWindowPositionChanged();
            for v in &self.views {
                let _ = v.controller().NotifyParentWindowPositionChanged();
            }
        }
    }

    fn show(&mut self, s: Option<Svc>) {
        self.shown = s;
        for svc in Svc::ALL {
            let _ = self.view(svc).set_visible(Some(svc) == s);
        }
        self.notify_moved();
        log(format!(
            "VIEW shown={} (ytm={} spotify={})",
            s.map(Svc::key).unwrap_or("none"),
            if s == Some(Svc::Ytm) { "visible" } else { "hidden" },
            if s == Some(Svc::Spotify) { "visible" } else { "hidden" },
        ));
        self.refresh_frame();
    }

    fn set_muted(&mut self, s: Svc, muted: bool) {
        let r = self
            .view(s)
            .webview()
            .cast::<ICoreWebView2_8>()
            .and_then(|w| unsafe { w.SetIsMuted(muted) });
        self.muted[s.idx()] = muted;
        log(format!("MUTE {} muted={muted} result={r:?}", s.key()));
        self.refresh_frame();
    }

    fn page_cmd(&self, s: Svc, cmd: &str) {
        let js = format!(
            "window.__duetport && window.__duetport.cmd({})",
            serde_json::to_string(cmd).unwrap()
        );
        let r = self.view(s).evaluate_script(&js);
        log(format!("CMD -> {} {cmd} {r:?}", s.key()));
    }

    fn refresh_frame(&self) {
        let line = |s: Svc| {
            let n = &self.now[s.idx()];
            let mut t = format!(
                "{}: {} {}{}{}",
                s.label(),
                if n.playing { "playing" } else { "paused" },
                n.title,
                if n.artist.is_empty() { String::new() } else { format!(" - {}", n.artist) },
                if n.audible { "  [audible]" } else { "" },
            );
            if self.muted[s.idx()] {
                t.push_str("  [muted]");
            }
            if self.owner == Some(s) {
                t.push_str("  [media keys]");
            }
            t
        };
        let state = serde_json::json!({
            "shown": self.shown.map(Svc::key),
            "muted": { "ytm": self.muted[0], "spotify": self.muted[1] },
            "lines": { "ytm": line(Svc::Ytm), "spotify": line(Svc::Spotify) },
        });
        let _ = self
            .frame
            .evaluate_script(&format!("window.dpUpdate && window.dpUpdate({state})"));
    }

    fn update_smtc(&mut self) {
        let Some(smtc) = &self.smtc else { return };
        let Some(owner) = self.owner else { return };
        let n = self.now[owner.idx()].clone();
        let key = format!("{}|{}|{:?}", n.title, n.artist, n.art);
        if key != self.smtc_meta_key {
            self.smtc_meta_key = key;
            let r = smtc.set_meta(&n.title, &n.artist, n.art.as_deref());
            log(format!("SMTC meta owner={} title={:?} result={r:?}", owner.key(), n.title));
        }
        let _ = smtc.set_playing(n.playing);
        if let (Some(d), Some(p)) = (n.duration, n.position) {
            let _ = smtc.set_timeline(p, d);
        }
    }

    fn on_frame(&mut self, body: &str, control_flow: &mut ControlFlow) {
        let v: Value = serde_json::from_str(body).unwrap_or(Value::Null);
        let cmd = v["cmd"].as_str().unwrap_or("");
        let svc = v["svc"].as_str().and_then(Svc::from_key);
        log(format!("UI {cmd} {}", svc.map(Svc::key).unwrap_or("")));
        match (cmd, svc) {
            ("show", Some(s)) => self.show(Some(s)),
            ("mute", Some(s)) => self.set_muted(s, !self.muted[s.idx()]),
            ("hideviews", _) => self.show(None),
            ("home", _) => {
                if let Some(s) = self.shown {
                    let r = self.view(s).load_url(s.url());
                    log(format!("HOME {} {r:?}", s.key()));
                }
            }
            ("minimize", _) => self.window.set_minimized(true),
            ("totray", _) => {
                self.window.set_visible(false);
                log("WINDOW hidden to tray");
            }
            ("probe", _) => Svc::ALL.into_iter().for_each(|s| self.page_cmd(s, "probeDrm")),
            ("snapshot", _) => Svc::ALL.into_iter().for_each(|s| self.page_cmd(s, "snapshot")),
            ("mark", _) => {
                self.marks += 1;
                log(format!("===== MARK {} =====", self.marks));
            }
            ("quit", _) => *control_flow = ControlFlow::Exit,
            _ => {}
        }
    }

    fn on_page(&mut self, svc: Svc, source: &str, body: &str) {
        let host_ok = https_host(source).is_some_and(|h| svc.hosts().contains(&h));
        if !host_ok {
            log(format!("REJECTED ipc for {} from {}", svc.key(), redact(source)));
            return;
        }
        let v: Value = match serde_json::from_str(body) {
            Ok(v) => v,
            Err(e) => {
                log(format!("BAD ipc from {}: {e}", svc.key()));
                return;
            }
        };
        if v["svc"].as_str() != Some(svc.key()) {
            log(format!("REJECTED ipc svc mismatch {}", svc.key()));
            return;
        }
        let ty = v["type"].as_str().unwrap_or("?");
        let d = &v["data"];
        log(format!("PAGE {} {ty} {d}", svc.key()));
        let n = &mut self.now[svc.idx()];
        let mut was_playing = n.playing;
        match ty {
            "meta" => {
                n.title = d["title"].as_str().unwrap_or("").to_string();
                n.artist = d["artist"].as_str().unwrap_or("").to_string();
                n.art = d["artwork"]
                    .as_array()
                    .and_then(|a| a.last())
                    .and_then(|a| a["src"].as_str())
                    .filter(|s| s.starts_with("https://"))
                    .map(String::from);
            }
            "state" => n.playing = d["playbackState"].as_str() == Some("playing"),
            "media" => match d["ev"].as_str() {
                Some("play" | "playing") => n.playing = true,
                Some("pause" | "ended") => n.playing = false,
                _ => {}
            },
            "posState" => {
                n.duration = d["duration"].as_f64();
                n.position = d["position"].as_f64();
            }
            "time" => {
                n.duration = d["d"].as_f64();
                n.position = d["t"].as_f64();
            }
            _ => was_playing = n.playing,
        }
        if n.playing && (!was_playing || self.owner.is_none()) {
            self.owner = Some(svc);
        }
        self.update_smtc();
        self.refresh_frame();
    }

    fn on_smtc(&mut self, button: &'static str) {
        let target = self.owner.or(self.shown).unwrap_or(Svc::Ytm);
        log(format!("SMTC button={button} -> {}", target.key()));
        let cmd = match button {
            "play" => "play",
            "pause" => "pause",
            "next" => "next",
            "previous" => "previous",
            "toggle" => "toggle",
            _ => return,
        };
        self.page_cmd(target, cmd);
    }
}

// ---- building views -----------------------------------------------------------------------

fn browser_args(keep_media_keys: bool) -> String {
    // wry's own defaults, re-added because passing args replaces them.
    let mut disabled = vec!["msWebOOUI", "msPdfOOUI", "msSmartScreenProtection"];
    if !keep_media_keys {
        disabled.push("HardwareMediaKeyHandling");
    }
    format!(
        "--disable-features={} --autoplay-policy=no-user-gesture-required",
        disabled.join(",")
    )
}

fn build_service(
    window: &Window,
    env: webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Environment,
    svc: Svc,
    proxy: &EventLoopProxy<UserEvent>,
) -> wry::Result<WebView> {
    let cfg = serde_json::json!({ "svc": svc.key(), "hosts": svc.hosts() });
    let script = format!("{}({cfg});", ADAPTER.trim_end().trim_end_matches(';'));
    let p = proxy.clone();
    let view = WebViewBuilder::new()
        .with_environment(env)
        .with_url(svc.url())
        .with_visible(false)
        .with_initialization_script(script)
        .with_ipc_handler(move |req| {
            let source = req.uri().to_string();
            let _ = p.send_event(UserEvent::Page { svc, source, body: req.into_body() });
        })
        .with_navigation_handler(move |url| {
            log(format!("NAV {} {}", svc.key(), redact(&url)));
            true
        })
        .with_on_page_load_handler(move |ev, url| {
            let ev = match ev {
                PageLoadEvent::Started => "started",
                PageLoadEvent::Finished => "finished",
            };
            log(format!("LOAD {} {ev} {}", svc.key(), redact(&url)));
        })
        .with_new_window_req_handler(move |url, _features| {
            let ok = https_host(&url).is_some_and(|h| svc.popup_hosts().contains(&h));
            log(format!("POPUP {} {} allowed={ok}", svc.key(), redact(&url)));
            if ok { NewWindowResponse::Allow } else { NewWindowResponse::Deny }
        })
        .with_devtools(true)
        .build_as_child(window)?;

    // Audio state per view, straight from WebView2.
    let p = proxy.clone();
    if let Ok(w8) = view.webview().cast::<ICoreWebView2_8>() {
        let mut token = Default::default();
        let r = unsafe {
            w8.add_IsDocumentPlayingAudioChanged(
                &IsDocumentPlayingAudioChangedEventHandler::create(Box::new(move |sender, _| {
                    if let Some(s) = sender {
                        let s8: ICoreWebView2_8 = s.cast()?;
                        let mut b = Default::default();
                        s8.IsDocumentPlayingAudio(&mut b)?;
                        let _ = p.send_event(UserEvent::Audio { svc, playing: b.as_bool() });
                    }
                    Ok(())
                })),
                &mut token,
            )
        };
        log(format!("audio watch {} {r:?}", svc.key()));
    }
    Ok(view)
}

fn tray_icon_image() -> Icon {
    // Two overlapping discs, drawn in code; no external artwork.
    const N: u32 = 32;
    let mut rgba = vec![0u8; (N * N * 4) as usize];
    for y in 0..N {
        for x in 0..N {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let d1 = ((fx - 12.0).powi(2) + (fy - 16.0).powi(2)).sqrt();
            let d2 = ((fx - 20.0).powi(2) + (fy - 16.0).powi(2)).sqrt();
            let i = ((y * N + x) * 4) as usize;
            let px = if d1 < 10.0 && d2 < 10.0 {
                [0xf5, 0xf5, 0xf5, 0xff]
            } else if d1 < 10.0 {
                [0x3a, 0x5b, 0xd9, 0xff]
            } else if d2 < 10.0 {
                [0xe0, 0x8a, 0x2e, 0xff]
            } else {
                [0, 0, 0, 0]
            };
            rgba[i..i + 4].copy_from_slice(&px);
        }
    }
    Icon::from_rgba(rgba, N, N).expect("icon")
}

fn main() -> wry::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let keep_media_keys = args.iter().any(|a| a == "--keep-webview-media-keys");
    let use_aumid = args.iter().any(|a| a == "--aumid");

    let repo = repo_dir();
    let logs = repo.join("logs");
    let _ = fs::create_dir_all(&logs);
    let log_path = logs.join(format!(
        "spike-{}.log",
        chrono::Local::now().format("%Y%m%d-%H%M%S")
    ));
    let file = File::create(&log_path).expect("log file");
    let _ = LOG.set(Mutex::new((file, Instant::now())));
    let profile = repo.join(".webview-profile");

    log(format!("duetport-spike start, log {}", log_path.display()));
    log(format!("WebView2 runtime {:?}", wry::webview_version()));
    log(format!("profile {}", profile.display()));
    log(format!("flags keep_media_keys={keep_media_keys} aumid={use_aumid}"));
    log(format!("browser args: {}", browser_args(keep_media_keys)));

    if use_aumid {
        let r = unsafe {
            windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(windows::core::w!(
                "CrispTech.Duetport"
            ))
        };
        log(format!("AUMID set {r:?}"));
    }

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let window = WindowBuilder::new()
        .with_title("Duetport spike")
        .with_inner_size(tao::dpi::LogicalSize::new(1280.0, 820.0))
        .build(&event_loop)
        .expect("window");

    let mut ctx = WebContext::new(Some(profile));
    let p = proxy.clone();
    let frame = WebViewBuilder::new_with_web_context(&mut ctx)
        .with_additional_browser_args(browser_args(keep_media_keys))
        .with_html(FRAME)
        .with_ipc_handler(move |req| {
            let _ = p.send_event(UserEvent::Frame(req.into_body()));
        })
        .build_as_child(&window)?;
    let env = frame.environment();

    let views = vec![
        build_service(&window, env.clone(), Svc::Ytm, &proxy)?,
        build_service(&window, env, Svc::Spotify, &proxy)?,
    ];

    let p = Mutex::new(proxy.clone());
    let smtc = smtc::Smtc::new(window.hwnd(), move |b| {
        if let Ok(p) = p.lock() {
            let _ = p.send_event(UserEvent::Smtc(b));
        }
    });
    log(format!("SMTC init {:?}", smtc.as_ref().err()));

    let p = Mutex::new(proxy.clone());
    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
        if let Ok(p) = p.lock() {
            let _ = p.send_event(UserEvent::Menu(e.id));
        }
    })));
    let p = Mutex::new(proxy.clone());
    TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
        if let TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        } = e
        {
            if let Ok(p) = p.lock() {
                let _ = p.send_event(UserEvent::TrayClick);
            }
        }
    }));

    let show_item = MenuItem::new("Show", true, None);
    let quit_item = MenuItem::new("Quit", true, None);

    let mut app = App {
        window,
        frame,
        views,
        shown: None,
        muted: [false; 2],
        now: Default::default(),
        owner: None,
        smtc: smtc.ok(),
        tray: None,
        show_id: show_item.id().clone(),
        quit_id: quit_item.id().clone(),
        marks: 0,
        smtc_meta_key: String::new(),
    };
    app.layout();
    app.show(Some(Svc::Ytm));

    let mut ctx = Some(ctx);
    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::NewEvents(StartCause::Init) => {
                let menu = Menu::new();
                let _ = menu.append_items(&[&show_item, &quit_item]);
                app.tray = TrayIconBuilder::new()
                    .with_menu(Box::new(menu))
                    .with_tooltip("Duetport spike")
                    .with_icon(tray_icon_image())
                    .build()
                    .map_err(|e| log(format!("tray error {e}")))
                    .ok();
            }
            Event::WindowEvent { event, .. } => match event {
                WindowEvent::CloseRequested => *control_flow = ControlFlow::Exit,
                WindowEvent::Resized(s) => {
                    if s.width == 0 && s.height == 0 {
                        log("WINDOW minimised");
                    }
                    app.layout();
                    app.notify_moved();
                }
                WindowEvent::ScaleFactorChanged { .. } => app.layout(),
                WindowEvent::Moved(_) => app.notify_moved(),
                WindowEvent::Focused(f) => log(format!("WINDOW focused={f}")),
                _ => {}
            },
            Event::UserEvent(ev) => match ev {
                UserEvent::Frame(b) => app.on_frame(&b, control_flow),
                UserEvent::Page { svc, source, body } => app.on_page(svc, &source, &body),
                UserEvent::Audio { svc, playing } => {
                    app.now[svc.idx()].audible = playing;
                    log(format!("AUDIO {} audible={playing}", svc.key()));
                    app.refresh_frame();
                }
                UserEvent::Smtc(b) => app.on_smtc(b),
                UserEvent::Menu(id) => {
                    if id == app.quit_id {
                        *control_flow = ControlFlow::Exit;
                    } else if id == app.show_id {
                        app.window.set_visible(true);
                        app.window.set_minimized(false);
                        app.window.set_focus();
                        log("WINDOW shown from tray");
                    }
                }
                UserEvent::TrayClick => {
                    app.window.set_visible(true);
                    app.window.set_minimized(false);
                    app.window.set_focus();
                    log("WINDOW shown from tray click");
                }
            },
            Event::LoopDestroyed => {
                log("exit");
                ctx.take();
            }
            _ => {}
        }
    });
}
