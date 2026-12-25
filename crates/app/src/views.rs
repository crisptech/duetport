//! Building the web views. All of them share one WebView2 environment (one browser process,
//! one profile): the frame is built first with the profile and browser arguments, the others
//! reuse its environment.

use crate::{
    UserEvent, assets,
    log::{log, redact},
};
use duetport_core::{ServiceConfig, layout::Rect as PageRect, protocol};
use std::time::Instant;
use tao::{event_loop::EventLoopProxy, window::Window};
use webview2_com::{
    Microsoft::Web::WebView2::Win32::{COREWEBVIEW2_WEB_ERROR_STATUS, ICoreWebView2_8, ICoreWebView2Environment, ICoreWebView2NewWindowRequestedEventArgs3},
    NavigationCompletedEventHandler, NewWindowRequestedEventHandler, take_pwstr,
};
use windows::Win32::{
    Foundation::RECT,
    UI::WindowsAndMessaging::{HWND_TOP, SWP_NOACTIVATE, SetWindowPos},
};
use windows_core::{Interface, PWSTR};
use wry::{
    NewWindowResponse, Rect, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows,
    dpi::{PhysicalPosition, PhysicalSize},
};

const BG: (u8, u8, u8, u8) = (15, 15, 19, 255);
pub const FRAME_URL: &str = "http://duetport.localhost/index.html";
pub const MINI_URL: &str = "http://duetport.localhost/mini.html";

fn devtools() -> bool {
    cfg!(any(debug_assertions, feature = "devtools"))
}

pub fn rect(r: duetport_core::layout::Rect) -> Rect {
    Rect { position: PhysicalPosition::new(r.x, r.y).into(), size: PhysicalSize::new(r.w, r.h).into() }
}

/// Our own page (frame or mini player): served from inside the exe, never navigates away.
fn own_page<'a>(builder: WebViewBuilder<'a>, url: &str, proxy: &EventLoopProxy<UserEvent>, mini: bool, fixture: bool) -> WebViewBuilder<'a> {
    let p = proxy.clone();
    // In fixture mode the bar shows the fixture's artwork, which only that protocol serves.
    let builder = if fixture { builder.with_custom_protocol("fixture".into(), |_id, req| assets::serve(assets::fixture_file, req)) } else { builder };
    builder
        .with_custom_protocol("duetport".into(), |_id, req| assets::serve(assets::frame_file, req))
        .with_url(url)
        .with_background_color(BG)
        .with_ipc_handler(move |req| {
            let source = req.uri().to_string();
            let body = req.into_body();
            let _ = p.send_event(if mini { UserEvent::Mini { source, body } } else { UserEvent::Frame { source, body } });
        })
        .with_navigation_handler(|url| url.starts_with("http://duetport.localhost/"))
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_default_context_menus(false)
        .with_browser_accelerator_keys(false)
        .with_devtools(devtools())
}

pub fn build_frame(window: &Window, ctx: &mut WebContext, args: String, proxy: &EventLoopProxy<UserEvent>, fixture: bool) -> wry::Result<WebView> {
    own_page(WebViewBuilder::new_with_web_context(ctx).with_additional_browser_args(args), FRAME_URL, proxy, false, fixture).build_as_child(window)
}

pub fn build_mini(window: &Window, env: ICoreWebView2Environment, proxy: &EventLoopProxy<UserEvent>, fixture: bool) -> wry::Result<WebView> {
    let size = window.inner_size();
    own_page(WebViewBuilder::new().with_environment(env), MINI_URL, proxy, true, fixture)
        .with_bounds(Rect { position: PhysicalPosition::new(0, 0).into(), size: size.into() })
        .build_as_child(window)
}

/// Who asked for the popup now being decided: wry's handler gives only its address.
type Opener = std::sync::Arc<std::sync::Mutex<String>>;

/// Notes the address of the frame that asks for each popup. WebView2 calls this in the same event
/// wry answers a moment later, from the message loop.
fn watch_openers(v: &WebView, opener: Opener) -> windows_core::Result<()> {
    let handler = NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
        let source = args.and_then(|a| {
            let frame = unsafe { a.cast::<ICoreWebView2NewWindowRequestedEventArgs3>().ok()?.OriginalSourceFrameInfo().ok()? };
            let mut s = PWSTR::null();
            unsafe { frame.Source(&mut s).ok()? };
            Some(take_pwstr(s))
        });
        *opener.lock().unwrap_or_else(|e| e.into_inner()) = source.unwrap_or_default();
        Ok(())
    }));
    let mut token = 0i64;
    unsafe { v.webview().add_NewWindowRequested(&handler, &mut token) }
}

/// `bounds`: the view's real place from the start. SoundCloud measures its sign-in form once, while
/// it loads, so a view given its size later shows only the top of that form.
pub fn build_service(
    window: &Window,
    bounds: Rect,
    env: ICoreWebView2Environment,
    cfg: &ServiceConfig,
    theme: bool,
    fixture: bool,
    proxy: &EventLoopProxy<UserEvent>,
) -> wry::Result<WebView> {
    let svc = cfg.svc;
    let p = proxy.clone();
    let popup_cfg = cfg.clone();
    let opener = Opener::default();
    let asked_by = opener.clone();
    let last_external = std::sync::Mutex::new(Instant::now() - std::time::Duration::from_secs(10));
    let mut b = WebViewBuilder::new()
        .with_environment(env)
        .with_url(&cfg.url)
        .with_visible(false)
        .with_bounds(bounds)
        .with_background_color(BG)
        .with_initialization_script(assets::adapter_script(cfg, theme))
        .with_ipc_handler(move |req| {
            let source = req.uri().to_string();
            let _ = p.send_event(UserEvent::Page { svc, source, body: req.into_body() });
        })
        .with_new_window_req_handler(move |url, _features| {
            let by = std::mem::take(&mut *asked_by.lock().unwrap_or_else(|e| e.into_inner()));
            if protocol::popup_ok(&url, &popup_cfg) || protocol::blank_popup_ok(&url, &by, &popup_cfg) {
                log(format!("popup {} {} allowed (sign-in)", svc.key(), redact(&url)));
                return NewWindowResponse::Allow;
            }
            // Other links open in the default browser, at most one every 2 s.
            let mut last = last_external.lock().unwrap_or_else(|e| e.into_inner());
            if url.starts_with("https://") && last.elapsed().as_secs_f64() > 2.0 {
                *last = Instant::now();
                let ok = crate::winutil::open_url(&url);
                log(format!("popup {} {} opened in browser={ok}", svc.key(), redact(&url)));
            } else {
                log(format!("popup {} {} denied (asked by {})", svc.key(), redact(&url), redact(&by)));
            }
            NewWindowResponse::Deny
        })
        .with_devtools(devtools());
    if fixture {
        b = b.with_custom_protocol("fixture".into(), |_id, req| assets::serve(assets::fixture_file, req));
    }
    let v = b.build_as_child(window)?;
    if let Err(e) = watch_openers(&v, opener) {
        log(format!("{}: popup watch not set: {e}", svc.key()));
    }
    Ok(v)
}

/// Reports how each top-level navigation of a service view ended, so a page that could not be
/// reached (no connection, the site down) is shown as such instead of "Loading" forever.
pub fn watch_loads(v: &WebView, svc: duetport_core::Svc, proxy: &EventLoopProxy<UserEvent>) {
    let p = proxy.clone();
    let handler = NavigationCompletedEventHandler::create(Box::new(move |_, args| {
        if let Some(args) = args {
            let mut ok = windows_core::BOOL::default();
            let mut status = COREWEBVIEW2_WEB_ERROR_STATUS(0);
            unsafe {
                args.IsSuccess(&mut ok)?;
                args.WebErrorStatus(&mut status)?;
            }
            let _ = p.send_event(UserEvent::Load { svc, ok: ok.as_bool(), status: status.0 });
        }
        Ok(())
    }));
    let mut token = 0i64;
    if let Err(e) = unsafe { v.webview().add_NavigationCompleted(&handler, &mut token) } {
        log(format!("{}: load watch not set: {e}", svc.key()));
    }
}

pub fn set_muted(v: &WebView, muted: bool) -> windows_core::Result<()> {
    unsafe { v.webview().cast::<ICoreWebView2_8>()?.SetIsMuted(muted) }
}

pub fn is_muted(v: &WebView) -> Option<bool> {
    let w8 = v.webview().cast::<ICoreWebView2_8>().ok()?;
    let mut b = Default::default();
    unsafe { w8.IsMuted(&mut b).ok()? };
    Some(b.as_bool())
}

pub fn is_visible(v: &WebView) -> Option<bool> {
    let mut b = Default::default();
    unsafe { v.controller().IsVisible(&mut b).ok()? };
    Some(b.as_bool())
}

/// The size the page itself has, however much of it shows.
pub fn page_size(v: &WebView) -> Option<(u32, u32)> {
    let mut b = RECT::default();
    unsafe { v.controller().Bounds(&mut b).ok()? };
    Some(((b.right - b.left) as u32, (b.bottom - b.top) as u32))
}

/// Shows only `part` of a page, at `at` in the window its view is in: the page keeps its size, its
/// view is cut down to that part, and nothing else of it can be seen or pressed.
pub fn show_part(v: &WebView, page: PageRect, part: PageRect, at: PageRect) {
    let (l, t) = (-part.x, -part.y);
    unsafe {
        let _ = v.controller().SetBounds(RECT { left: l, top: t, right: l + page.w as i32, bottom: t + page.h as i32 });
        let _ = SetWindowPos(v.hwnd(), Some(HWND_TOP), at.x, at.y, part.w as i32, part.h as i32, SWP_NOACTIVATE);
    }
    let _ = v.set_visible(true);
    notify_moved(v);
}

/// wry only forwards parent-window moves to WebView2 for top-level views, not child views.
/// Without this, WebView2's composition window stays at its old screen position and the page
/// renders offset by the window's distance from the screen corner.
pub fn notify_moved(v: &WebView) {
    unsafe {
        let _ = v.controller().NotifyParentWindowPositionChanged();
    }
}
