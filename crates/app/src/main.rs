//! Duetport: YouTube Music, Spotify and SoundCloud's web players in one window, with one now-playing bar,
//! one Windows media-controls entry, a tray icon and a mini player.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod assets;
mod discord;
mod fake_discord;
mod filedialog;
mod log;
mod selftest;
mod skip;
mod smtc;
mod toast;
mod tray;
mod views;
mod winutil;

use app::{App, VERSION};
use duetport_core::{
    ServiceConfig, Svc, browser_args::browser_args, history::History, mixes::Mixes, paths::strip_verbatim, queue::Queue, settings::Settings, state::Player, update,
};
use log::log;
use std::{
    path::PathBuf,
    sync::Mutex,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tao::{
    dpi::{PhysicalPosition, PhysicalSize},
    event::{Event, StartCause, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    platform::windows::{IconExtWindows, WindowExtWindows},
    window::{Icon, WindowBuilder},
};
use tray_icon::{MouseButton, MouseButtonState, TrayIconEvent, menu::MenuEvent};
use wry::{WebContext, WebViewExtWindows};

#[derive(Debug)]
pub enum UserEvent {
    Frame { source: String, body: String },
    Mini { source: String, body: String },
    Page { svc: Svc, source: String, body: String },
    /// A service view's top-level navigation ended (`status`: WebView2's web error status).
    Load { svc: Svc, ok: bool, status: i32 },
    Smtc(&'static str),
    Menu(tray_icon::menu::MenuId),
    TrayClick,
    Tick,
    /// While the pointer is at Skip ad: time to look where it is.
    SkipPoll,
    Script { key: String, value: String },
    /// The link to the Discord app changed (which of its threads says so, and what to).
    Discord(u32, discord::Link),
    /// The song pop-up was clicked.
    ToastClick,
    /// A file picked in Windows' dialog: to save mix `id` to, or (`None`) to read a mix from.
    MixFile { id: Option<u32>, path: PathBuf },
}

const HELP: &str = "Duetport: YouTube Music, Spotify and SoundCloud's web players in one window.

Usage: duetport [options]

  --profile <dir>     Keep the web profile, settings and logs in <dir>
                      (default: %LOCALAPPDATA%\\Duetport)
  --fixture           Load built-in test pages instead of the real services
  --selftest <file>   Run the built-in checks against the test pages, write a JSON
                      report to <file> and exit (code 0 when every check passed)
  --keep-webview-media-keys
                      Leave WebView2's own media keys on (debugging; gives a second
                      media-controls entry)
  --version           Print the version
  --help              Print this help
";

struct Args {
    profile: Option<PathBuf>,
    fixture: bool,
    selftest: Option<PathBuf>,
    keep_media_keys: bool,
    /// Debug builds: record nothing in the listening history (test runs in a real profile).
    no_history: bool,
}

fn parse_args() -> Result<Args, String> {
    let mut a = Args { profile: None, fixture: false, selftest: None, keep_media_keys: false, no_history: false };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--profile" => a.profile = Some(PathBuf::from(it.next().ok_or("--profile needs a folder")?)),
            "--fixture" => a.fixture = true,
            "--selftest" => {
                a.selftest = Some(PathBuf::from(it.next().ok_or("--selftest needs a report file")?));
                a.fixture = true;
            }
            "--keep-webview-media-keys" => a.keep_media_keys = true,
            "--no-history" if cfg!(debug_assertions) => a.no_history = true,
            "--version" | "-V" => {
                winutil::attach_parent_console();
                println!("duetport {VERSION}");
                std::process::exit(0);
            }
            "--help" | "-h" | "/?" => {
                winutil::attach_parent_console();
                print!("{HELP}");
                std::process::exit(0);
            }
            other => return Err(format!("unknown option {other}")),
        }
    }
    Ok(a)
}

/// The data folder as a plain path: WebView2 given a verbatim `\\?\` path keeps cookies in
/// memory only, losing every sign-in on exit.
fn data_dir(args: &Args) -> PathBuf {
    let p = match &args.profile {
        Some(p) => std::path::absolute(p).unwrap_or(p.clone()),
        // Debug builds keep their profile in the repo, away from an installed copy's sign-ins.
        None if cfg!(debug_assertions) => PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..").join(".webview-profile"),
        None => {
            let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
            base.join("Duetport")
        }
    };
    let p = std::path::absolute(&p).unwrap_or(p);
    // Fold `..` away without canonicalize (which would add the `\\?\` prefix).
    let p: PathBuf = p.components().fold(PathBuf::new(), |mut acc, c| {
        match c {
            std::path::Component::ParentDir => {
                acc.pop();
            }
            std::path::Component::CurDir => {}
            other => acc.push(other),
        }
        acc
    });
    PathBuf::from(strip_verbatim(&p.to_string_lossy()))
}

fn main() {
    // Startup times in the log count from here, so they include building the window and views.
    let process_start = Instant::now();
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            winutil::attach_parent_console();
            eprintln!("{e}\n\n{HELP}");
            std::process::exit(2);
        }
    };
    let mut args = args;
    if args.selftest.is_some() && args.profile.is_none() {
        // The self-test never touches the real profile.
        let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
        args.profile = Some(std::env::temp_dir().join(format!("duetport-selftest-{stamp}-{}", std::process::id())));
    }
    let data = data_dir(&args);
    log::init(&data.join("logs"));
    let webview2 = wry::webview_version();
    log(format!("Duetport {VERSION} starting; WebView2 {}", webview2.as_deref().unwrap_or("not found")));
    if webview2.is_err() {
        winutil::webview2_missing();
        return;
    }
    if !cfg!(debug_assertions) {
        // Debug builds have no installed shortcut to tie the ID to.
        log(format!("app id set: {}", winutil::set_app_id()));
    }

    // One instance per data folder.
    let mutex_name = format!("Local\\Duetport-{:x}", data.to_string_lossy().to_lowercase().bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3)));
    let Some(_instance) = winutil::SingleInstance::acquire(&mutex_name) else {
        log("another Duetport is running with this profile; brought it forward");
        return;
    };

    let settings_path = data.join("settings.json");
    let (settings, note) = Settings::load(&settings_path);
    log(format!("settings: {note:?}"));
    let history_path = data.join("history.json");
    let (history, note) = History::load(&history_path);
    log(format!("history: {note:?}, {} plays{}", history.len(), if args.no_history { "; nothing recorded this run (--no-history)" } else { "" }));
    let queue_path = data.join("queue.json");
    let (queue, note) = Queue::load(&queue_path);
    log(format!("queue: {note:?}, {} songs waiting", queue.items().len()));

    let mixes_path = data.join("mixes.json");
    let (mixes, note) = Mixes::load(&mixes_path);
    log(format!("mixes: {note:?}, {}", mixes.list().len()));

    let cfgs = if args.fixture { Svc::ALL.map(ServiceConfig::fixture) } else { Svc::ALL.map(ServiceConfig::real) };
    let shown = Svc::from_key(&settings.last_service).unwrap_or(Svc::Ytm);

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let window_icon = Icon::from_resource(1, None).ok();
    let mut wb = WindowBuilder::new()
        .with_title("Duetport")
        .with_min_inner_size(tao::dpi::LogicalSize::new(720.0, 460.0))
        .with_inner_size(tao::dpi::LogicalSize::new(1280.0, 820.0))
        .with_window_icon(window_icon.clone())
        .with_visible(false);
    if let Some(w) = settings.window {
        let on_screen = event_loop.available_monitors().any(|m| {
            let (p, s) = (m.position(), m.size());
            w.x + 40 >= p.x && w.y >= p.y - 8 && w.x + 40 < p.x + s.width as i32 && w.y + 40 < p.y + s.height as i32
        });
        if on_screen {
            wb = wb.with_position(PhysicalPosition::new(w.x, w.y)).with_inner_size(PhysicalSize::new(w.w, w.h)).with_maximized(w.maximized);
        }
    }
    let window = wb.build(&event_loop).expect("main window");

    let mut ctx = WebContext::new(Some(data.clone()));
    let frame = views::build_frame(&window, &mut ctx, browser_args(args.keep_media_keys), &proxy, args.fixture).expect("frame view");
    let env = frame.environment();
    log(format!("profile {}", if args.profile.is_some() { "custom" } else { "default" }));

    let p = Mutex::new(proxy.clone());
    let smtc = smtc::Smtc::new(window.hwnd(), move |b| {
        if let Ok(p) = p.lock() {
            let _ = p.send_event(UserEvent::Smtc(b));
        }
    });
    if let Err(e) = &smtc {
        log(format!("media controls unavailable: {e}"));
    }

    let p = Mutex::new(proxy.clone());
    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
        if let Ok(p) = p.lock() {
            let _ = p.send_event(UserEvent::Menu(e.id));
        }
    })));
    let p = Mutex::new(proxy.clone());
    TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
        if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e
            && let Ok(p) = p.lock()
        {
            let _ = p.send_event(UserEvent::TrayClick);
        }
    }));

    // A steady tick for the media-controls timeline, search polling and the self-test.
    let tick_ms = if args.selftest.is_some() { 200 } else { 250 };
    let p = proxy.clone();
    std::thread::spawn(move || {
        while p.send_event(UserEvent::Tick).is_ok() {
            std::thread::sleep(Duration::from_millis(tick_ms));
        }
    });

    let now_unix = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let update_due = settings.update_check && !args.fixture && update::check_due(settings.last_update_check, now_unix);
    let mut app = App {
        window,
        frame,
        views: [const { None }; Svc::COUNT],
        cfgs,
        env,
        proxy: proxy.clone(),
        player: Player::new(shown, settings.ad_mute),
        settings,
        settings_path,
        settings_open: false,
        smtc: smtc.ok(),
        tray: None,
        mini: None,
        frame_ready: false,
        update: None,
        update_due,
        started: process_start,
        window_icon,
        quit: false,
        ready_logged: Default::default(),
        last_timeline: Instant::now(),
        last_slow_tick: Instant::now(),
        fixture: args.fixture,
        search: Default::default(),
        history,
        history_path,
        no_history: args.no_history,
        last_listen: Instant::now(),
        last_pos: None,
        last_history_save: Instant::now(),
        picks: Default::default(),
        settings_dirty: false,
        waking: Default::default(),
        media_started: Default::default(),
        skip_pressed: None,
        skip_return: None,
        skip_pointed: None,
        skip: Default::default(),
        likes: Default::default(),
        queue,
        queue_path,
        mixes,
        mixes_path,
        elsewhere: Default::default(),
        looked: Vec::new(),
        play_on_row: None,
        reading_since: None,
        lyrics: Default::default(),
        hold_sent: Default::default(),
        sleep: Default::default(),
        popup: Default::default(),
        toaster: toast::Toaster::new(&data, proxy.clone()),
        queue_started_ms: None,
        rolled: Default::default(),
        presence: Default::default(),
        discord: discord::Discord::new(proxy.clone(), args.fixture),
    };
    app.discord.set_on(app.settings.discord);
    for svc in Svc::ALL {
        if app.settings.is_on(svc) {
            app.load_service(svc);
        } else {
            app.sync_service(svc);
            log(format!("{} is switched off", svc.key()));
        }
    }
    app.sync_look();
    app.layout();
    app.show(shown);
    // Duetport opens on Home; the last service is one click (or Esc) away.
    app.set_home_open(true);
    app.window.set_visible(true);
    app.notify_moved();

    let mut selftest = args.selftest.clone().map(|p| selftest::SelfTest::new(p, data.clone()));
    // The self-test counts song pop-ups but never puts one on screen.
    app.toaster.dry = selftest.is_some();
    let mut exit_code = 0;
    let mut ctx = Some(ctx);

    event_loop.run(move |event, target, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::NewEvents(StartCause::Init) => match tray::Tray::new() {
                Ok(t) => app.tray = Some(t),
                Err(e) => log(format!("tray icon unavailable: {e}")),
            },
            Event::WindowEvent { event, window_id, .. } => {
                if Some(window_id) == app.mini_window_id() {
                    match event {
                        WindowEvent::CloseRequested => app.close_mini(),
                        WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => app.mini_resized(),
                        WindowEvent::Moved(_) => app.mini_moved(),
                        _ => {}
                    }
                    return;
                }
                match event {
                    WindowEvent::CloseRequested => {
                        if app.settings.close_to_tray && app.tray.is_some() {
                            app.hide_to_tray();
                        } else {
                            app.quit = true;
                        }
                    }
                    WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => app.layout(),
                    WindowEvent::Moved(_) => app.notify_moved(),
                    _ => {}
                }
            }
            Event::UserEvent(ev) => match ev {
                UserEvent::Frame { source, body } => app.on_own_page(&source, &body, false, target),
                UserEvent::Mini { source, body } => app.on_own_page(&source, &body, true, target),
                UserEvent::Page { svc, source, body } => app.on_page(svc, &source, &body),
                UserEvent::Load { svc, ok, status } => app.on_load(svc, ok, status),
                UserEvent::Smtc(b) => app.on_smtc(b),
                UserEvent::Menu(id) => {
                    if let Some(a) = app.tray.as_ref().and_then(|t| t.action(&id)) {
                        app.on_tray(a, target);
                    }
                }
                UserEvent::TrayClick | UserEvent::ToastClick => app.show_main(),
                UserEvent::Discord(turn, link) => {
                    if app.discord.report(turn, link) {
                        app.push_state();
                    }
                }
                UserEvent::MixFile { id, path } => app.on_mix_file(id, path),
                UserEvent::SkipPoll => app.on_skip_poll(),
                UserEvent::Tick => {
                    app.tick();
                    if let Some(st) = &mut selftest
                        && let Some(code) = st.tick(&mut app, target)
                    {
                        exit_code = code;
                        app.quit = true;
                    }
                }
                UserEvent::Script { key, value } => {
                    if let Some(st) = &mut selftest {
                        st.script_result(key, value);
                    }
                }
            },
            Event::LoopDestroyed => {
                app.remember_bounds();
                app.save_settings();
                app.save_history();
                app.save_queue();
                app.save_mixes();
                log(format!("exit {exit_code}"));
                app.mini.take();
                ctx.take();
            }
            _ => {}
        }
        if app.quit {
            app.remember_bounds();
            app.save_settings();
            app.save_history();
            app.save_queue();
            app.save_mixes();
            *control_flow = ControlFlow::ExitWithCode(exit_code);
        }
    });
}
