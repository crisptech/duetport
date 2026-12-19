//! The song-change pop-up: a silent Windows notification under Duetport's app ID (the one on the
//! installer's Start menu shortcut, which Windows needs before it shows notifications for an app).
//! A new one replaces the last. The artwork is fetched from the service's own image server into
//! `<data>\cache\` (Windows only shows local images for apps like ours); without it the
//! notification shows no picture. Clicking it brings Duetport forward.

use crate::{UserEvent, log::log, winutil::APP_ID};
use duetport_core::popup::{ART_KEEP, ART_MAX_BYTES, art_file, art_url, image_ext, toast_xml};
use std::{
    ffi::c_void,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use tao::event_loop::EventLoopProxy;
use windows::{
    Data::Xml::Dom::XmlDocument,
    Foundation::TypedEventHandler,
    UI::Notifications::{ToastNotification, ToastNotificationManager},
    Win32::{
        Networking::WinHttp::{
            INTERNET_DEFAULT_HTTPS_PORT, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER,
            WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders,
            WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
        },
        System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize},
    },
    core::{HSTRING, IInspectable, PCWSTR, w},
};

/// Whole fetch, from connecting to the last byte.
const FETCH_LIMIT: Duration = Duration::from_secs(2);

pub struct Toaster {
    cache: PathBuf,
    proxy: EventLoopProxy<UserEvent>,
    /// Bumped for every pop-up asked for; a slower earlier one never shows over a newer one.
    turn: Arc<AtomicU64>,
    /// The notification on screen, kept so its click handler stays alive.
    last: Arc<Mutex<Option<ToastNotification>>>,
    /// Self-test: count and log the pop-ups asked for, show none.
    pub dry: bool,
}

impl Toaster {
    pub fn new(data: &Path, proxy: EventLoopProxy<UserEvent>) -> Self {
        Self { cache: data.join("cache"), proxy, turn: Arc::default(), last: Arc::default(), dry: false }
    }

    /// Pop-ups asked for since the start.
    pub fn asked(&self) -> u64 {
        self.turn.load(Ordering::SeqCst)
    }

    /// Shows the pop-up for a song (on a worker thread: the artwork fetch can take up to 2 s).
    pub fn show(&self, title: String, artist: String, service: &'static str, art: Option<String>) {
        let me = self.turn.fetch_add(1, Ordering::SeqCst) + 1;
        if self.dry {
            return;
        }
        let (turn, last, cache, proxy) = (self.turn.clone(), self.last.clone(), self.cache.clone(), self.proxy.clone());
        std::thread::spawn(move || {
            let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
            let t0 = Instant::now();
            let image = art.as_deref().and_then(|u| cached_art(&cache, u));
            if turn.load(Ordering::SeqCst) != me {
                return;
            }
            let xml = toast_xml(&title, &artist, service, image.as_ref().and_then(|p| p.to_str()));
            match notify(&xml, proxy) {
                Ok(n) => {
                    *last.lock().unwrap() = Some(n);
                    log(format!("song pop-up shown ({}, artwork {} in {} ms)", service, if image.is_some() { "yes" } else { "no" }, t0.elapsed().as_millis()));
                }
                Err(e) => log(format!("song pop-up failed: {e}")),
            }
        });
    }
}

fn notify(xml: &str, proxy: EventLoopProxy<UserEvent>) -> windows::core::Result<ToastNotification> {
    let doc = XmlDocument::new()?;
    doc.LoadXml(&HSTRING::from(xml))?;
    let n = ToastNotification::CreateToastNotification(&doc)?;
    // Same tag and group: the new one replaces the last instead of piling up.
    n.SetTag(&HSTRING::from("song"))?;
    n.SetGroup(&HSTRING::from("duetport"))?;
    let proxy = Mutex::new(proxy);
    n.Activated(&TypedEventHandler::<ToastNotification, IInspectable>::new(move |_, _| {
        let _ = proxy.lock().unwrap().send_event(UserEvent::ToastClick);
        Ok(())
    }))?;
    ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_ID))?.Show(&n)?;
    Ok(n)
}

/// The artwork as a local file: from the cache when this address was fetched before, else
/// fetched now. Only the newest `ART_KEEP` files stay in the cache folder.
fn cached_art(cache: &Path, url: &str) -> Option<PathBuf> {
    for ext in ["jpg", "png", "webp", "gif"] {
        let p = cache.join(art_file(url, ext));
        if p.is_file() {
            return Some(p);
        }
    }
    let t0 = Instant::now();
    let bytes = match fetch(url) {
        Some(b) => b,
        None => {
            log(format!("song pop-up: no artwork ({} ms)", t0.elapsed().as_millis()));
            return None;
        }
    };
    let ext = image_ext(&bytes)?;
    std::fs::create_dir_all(cache).ok()?;
    let p = cache.join(art_file(url, ext));
    let tmp = p.with_extension("part");
    std::fs::write(&tmp, &bytes).ok()?;
    std::fs::rename(&tmp, &p).ok()?;
    trim_cache(cache);
    Some(p)
}

fn trim_cache(cache: &Path) {
    let Ok(rd) = std::fs::read_dir(cache) else { return };
    let mut files: Vec<_> = rd
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("art-"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    for (_, p) in files.into_iter().skip(ART_KEEP) {
        let _ = std::fs::remove_file(p);
    }
}

/// GET over https from an allowed image host: at most `ART_MAX_BYTES`, within `FETCH_LIMIT`,
/// status 200 only. `None` on anything else.
fn fetch(url: &str) -> Option<Vec<u8>> {
    let (host, path) = art_url(url)?;
    let start = Instant::now();
    let ms = FETCH_LIMIT.as_millis() as i32;
    struct H(*mut c_void);
    impl Drop for H {
        fn drop(&mut self) {
            if !self.0.is_null() {
                let _ = unsafe { WinHttpCloseHandle(self.0) };
            }
        }
    }
    unsafe {
        let session = H(WinHttpOpen(w!("Duetport"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0));
        if session.0.is_null() {
            return None;
        }
        WinHttpSetTimeouts(session.0, ms, ms, ms, ms).ok()?;
        let conn = H(WinHttpConnect(session.0, &HSTRING::from(host), INTERNET_DEFAULT_HTTPS_PORT, 0));
        if conn.0.is_null() {
            return None;
        }
        let req = H(WinHttpOpenRequest(conn.0, w!("GET"), &HSTRING::from(path), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), WINHTTP_FLAG_SECURE));
        if req.0.is_null() {
            return None;
        }
        WinHttpSendRequest(req.0, None, None, 0, 0, 0).ok()?;
        WinHttpReceiveResponse(req.0, std::ptr::null_mut()).ok()?;
        let mut status: u32 = 0;
        let mut size = std::mem::size_of::<u32>() as u32;
        WinHttpQueryHeaders(req.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some(&mut status as *mut u32 as *mut c_void), &mut size, std::ptr::null_mut()).ok()?;
        if status != 200 {
            return None;
        }
        let mut out = Vec::new();
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            if start.elapsed() > FETCH_LIMIT {
                return None;
            }
            let mut read = 0u32;
            WinHttpReadData(req.0, buf.as_mut_ptr() as *mut c_void, buf.len() as u32, &mut read).ok()?;
            if read == 0 {
                break;
            }
            out.extend_from_slice(&buf[..read as usize]);
            if out.len() > ART_MAX_BYTES {
                return None;
            }
        }
        Some(out)
    }
}
