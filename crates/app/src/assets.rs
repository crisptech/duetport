//! Files built into the exe and served to our views through custom protocols
//! (`http://duetport.localhost/` for the frame and mini player, `http://fixture.localhost/` for
//! the test fixture).

use duetport_core::{ServiceConfig, Svc};
use serde_json::json;
use std::borrow::Cow;
use wry::http::{Request, Response, header::CONTENT_TYPE};

macro_rules! asset {
    ($p:literal) => {
        include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/", $p))
    };
}

const COMMON_JS: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/adapters/common.js"));
const YTM_JS: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/adapters/ytm.js"));
const SPOTIFY_JS: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/adapters/spotify.js"));
const SOUNDCLOUD_JS: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/adapters/soundcloud.js"));
const YTM_CSS: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/themes/ytm.css"));
const SPOTIFY_CSS: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/themes/spotify.css"));
const SOUNDCLOUD_CSS: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/themes/soundcloud.css"));

fn mime(path: &str) -> &'static str {
    // A path with no extension is a page address (the stand-in's `watch`).
    let ext = path.rsplit_once('.').map(|(_, e)| e);
    match ext {
        Some("html") | None => "text/html; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        _ => "application/octet-stream",
    }
}

pub fn frame_file(path: &str) -> Option<&'static [u8]> {
    Some(match path {
        "index.html" => asset!("frame/index.html"),
        "frame.css" => asset!("frame/frame.css"),
        "frame.js" => asset!("frame/frame.js"),
        "services.js" => asset!("frame/services.js"),
        "mini.html" => asset!("frame/mini.html"),
        "mini.css" => asset!("frame/mini.css"),
        "mini.js" => asset!("frame/mini.js"),
        _ => return None,
    })
}

pub fn fixture_file(path: &str) -> Option<&'static [u8]> {
    Some(match path {
        // The stand-in page answers at its home, its own name and a watch address.
        "index.html" | "service.html" | "watch" => asset!("fixture/service.html"),
        "fixture.css" => asset!("fixture/fixture.css"),
        "fixture.js" => asset!("fixture/fixture.js"),
        "soundcloud.js" => asset!("fixture/soundcloud.js"),
        "n/pages/standby" => asset!("fixture/standby.html"),
        "art-1.svg" => asset!("fixture/art-1.svg"),
        "art-2.svg" => asset!("fixture/art-2.svg"),
        "art-3.svg" => asset!("fixture/art-3.svg"),
        "art-ad.svg" => asset!("fixture/art-ad.svg"),
        _ => return None,
    })
}

pub fn serve(table: fn(&str) -> Option<&'static [u8]>, req: Request<Vec<u8>>) -> Response<Cow<'static, [u8]>> {
    let path = req.uri().path().trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };
    match table(path) {
        Some(body) => Response::builder()
            .header(CONTENT_TYPE, mime(path))
            .header("Cache-Control", "no-store")
            .header("X-Content-Type-Options", "nosniff")
            .body(Cow::Borrowed(body))
            .unwrap(),
        None => Response::builder().status(404).body(Cow::Borrowed(&b"not found"[..])).unwrap(),
    }
}

/// The document-start script for one service view: the shared adapter called with this
/// service's settings and probes.
pub fn adapter_script(cfg: &ServiceConfig, theme: bool) -> String {
    let (svc_js, css) = match cfg.svc {
        Svc::Ytm => (YTM_JS, YTM_CSS),
        Svc::Spotify => (SPOTIFY_JS, SPOTIFY_CSS),
        Svc::SoundCloud => (SOUNDCLOUD_JS, SOUNDCLOUD_CSS),
    };
    let c = json!({ "svc": cfg.svc.key(), "hosts": cfg.hosts, "theme": theme, "css": css });
    format!("{}({c}, {});", COMMON_JS.trim_end().trim_end_matches(';'), svc_js.trim_end().trim_end_matches(';'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_addresses_are_served_as_pages() {
        assert!(mime("watch").starts_with("text/html"), "a download, not a page");
        assert!(mime("index.html").starts_with("text/html"));
        assert_eq!(mime("art-1.svg"), "image/svg+xml");
        assert_eq!(mime("blob.bin"), "application/octet-stream");
        assert!(fixture_file("watch").is_some() && fixture_file("index.html").is_some());
    }

    #[test]
    fn every_page_reference_is_served() {
        for page in ["index.html", "mini.html"] {
            let html = std::str::from_utf8(frame_file(page).unwrap()).unwrap();
            for r in html.split(['"', '\'']).filter(|s| s.ends_with(".css") || s.ends_with(".js")) {
                assert!(frame_file(r).is_some(), "{page} references {r}, which is not built in");
            }
        }
        let html = std::str::from_utf8(fixture_file("service.html").unwrap()).unwrap();
        for r in html.split('"').filter(|s| s.ends_with(".css") || s.ends_with(".js")) {
            assert!(fixture_file(r.trim_start_matches('/')).is_some(), "fixture references {r}");
        }
    }

    #[test]
    fn unknown_paths_are_404() {
        let req = Request::builder().uri("http://duetport.localhost/../../secret").body(Vec::new()).unwrap();
        assert_eq!(serve(frame_file, req).status(), 404);
        let req = Request::builder().uri("http://duetport.localhost/").body(Vec::new()).unwrap();
        let r = serve(frame_file, req);
        assert_eq!(r.status(), 200);
        assert_eq!(r.headers()[CONTENT_TYPE], "text/html; charset=utf-8");
    }

    #[test]
    fn adapter_script_is_one_call() {
        let s = adapter_script(&ServiceConfig::real(Svc::Spotify), true);
        assert!(s.contains("\"svc\":\"spotify\""));
        assert!(s.contains("\"theme\":true"));
        assert!(s.starts_with("// Duetport adapter") && s.trim_end().ends_with("})());"), "{}", &s[s.len() - 40..]);
        for svc in [YTM_JS, SPOTIFY_JS] {
            // Each service file is one expression that returns its object.
            assert!(svc.trim_end().ends_with("})()"), "service file must end with its IIFE call");
            for f in ["adHint()", "signedIn()", "search(q)", "collect(q)", "open(it)"] {
                assert!(svc.contains(f), "service file lacks {f}");
            }
        }
        assert!(!s.contains(".innerHTML") && !s.contains("eval(") && !s.contains("new Function"), "no innerHTML or eval in adapters");
    }

    #[test]
    fn no_em_dashes_in_user_facing_pages() {
        for page in ["index.html", "mini.html", "frame.js", "mini.js", "frame.css"] {
            let t = std::str::from_utf8(frame_file(page).unwrap()).unwrap();
            assert!(!t.contains('\u{2014}'), "{page} contains an em-dash");
        }
    }
}
