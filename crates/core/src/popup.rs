//! When to show the song-change pop-up: once per song, after it has played for a moment, never
//! for an ad, only with the setting on and Duetport's window out of sight (minimised, in the
//! tray or behind other windows; the mini player, when open, already shows the song).

use crate::state::NowPlaying;
use crate::svc::Svc;

/// A song must play this long before its pop-up (skipping through songs shows none).
pub const SETTLE_MS: u64 = 1500;

#[derive(Clone, Debug, Default)]
pub struct Popup {
    /// The last song decided on (shown or not), so each song is decided once.
    decided: Option<(Svc, String, String)>,
    /// The song playing now and since when.
    seen: Option<((Svc, String, String), u64)>,
}

impl Popup {
    /// Called on every tick. True when the pop-up for the song now playing should show now.
    pub fn tick(&mut self, np: Option<&NowPlaying>, show_allowed: bool, now_ms: u64) -> bool {
        let Some((n, t)) = np.and_then(|n| n.track.as_ref().map(|t| (n, t))) else {
            self.seen = None;
            return false;
        };
        if !n.playing || n.in_ad || t.title.is_empty() {
            self.seen = None;
            return false;
        }
        let key = (n.svc, t.title.clone(), t.artist.clone());
        if self.decided.as_ref() == Some(&key) {
            return false;
        }
        match &self.seen {
            Some((k, since)) if *k == key => {
                if now_ms.saturating_sub(*since) < SETTLE_MS {
                    return false;
                }
            }
            _ => {
                self.seen = Some((key, now_ms));
                return false;
            }
        }
        self.decided = Some(key);
        show_allowed
    }
}

// ---- The Windows notification -------------------------------------------------------------

/// The artwork is fetched only from the services' own image servers, over https.
const ART_HOSTS: [&str; 7] = [".sndcdn.com", "i.ytimg.com", ".googleusercontent.com", ".ggpht.com", "i.scdn.co", ".scdn.co", ".spotifycdn.com"];
/// Fetching the artwork gives up past this size.
pub const ART_MAX_BYTES: usize = 2 * 1024 * 1024;
/// Artwork files kept in the cache folder (the newest; older ones are deleted).
pub const ART_KEEP: usize = 8;

/// `https://<host>/<path>` with an allowed image host: (host, path with query). Anything else
/// (another scheme, a port, user info, another host) is `None`.
pub fn art_url(url: &str) -> Option<(String, String)> {
    let rest = url.strip_prefix("https://")?;
    let (host, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    let host = host.to_ascii_lowercase();
    let host_ok = !host.is_empty()
        && host.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
        && ART_HOSTS.iter().any(|h| if h.starts_with('.') { host.ends_with(h) } else { host == *h });
    let path_ok = url.len() <= 2048 && !path.chars().any(|c| c.is_whitespace() || c.is_control());
    (host_ok && path_ok).then(|| (host, path.split('#').next().unwrap_or("/").to_string()))
}

/// The file extension for image bytes Windows can show in a notification, from their first bytes.
pub fn image_ext(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("jpg")
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if bytes.len() > 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("webp")
    } else if bytes.starts_with(b"GIF8") {
        Some("gif")
    } else {
        None
    }
}

/// The cache file name for an artwork address (FNV-1a of the address; same address, same file).
pub fn art_file(url: &str, ext: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in url.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("art-{h:016x}.{ext}")
}

fn xml_escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&apos;"),
            c if c.is_control() => o.push(' '),
            c => o.push(c),
        }
    }
    o
}

/// The notification: the song's title and artist, the service as its attribution, the artwork
/// (a local file) when there is one. Silent, and clicking it brings Duetport forward.
pub fn toast_xml(title: &str, artist: &str, service: &str, image: Option<&str>) -> String {
    let cut = |s: &str, n: usize| s.trim().chars().take(n).collect::<String>();
    let img = image
        .map(|p| format!(r#"<image placement="appLogoOverride" src="{}"/>"#, xml_escape(&format!("file:///{}", p.replace('\\', "/")))))
        .unwrap_or_default();
    let artist = if artist.trim().is_empty() { String::new() } else { format!("<text>{}</text>", xml_escape(&cut(artist, 200))) };
    format!(
        r#"<toast activationType="foreground" launch="song"><visual><binding template="ToastGeneric">{img}<text>{}</text>{artist}<text placement="attribution">{}</text></binding></visual><audio silent="true"/></toast>"#,
        xml_escape(&cut(title, 200)),
        xml_escape(service)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::Track;

    #[test]
    fn artwork_only_from_the_services_image_servers() {
        assert_eq!(art_url("https://i.scdn.co/image/ab67616d0000b273"), Some(("i.scdn.co".into(), "/image/ab67616d0000b273".into())));
        assert_eq!(art_url("https://lh3.googleusercontent.com/abc=w544-h544"), Some(("lh3.googleusercontent.com".into(), "/abc=w544-h544".into())));
        assert_eq!(art_url("https://i1.sndcdn.com/artworks-x-t500x500.jpg"), Some(("i1.sndcdn.com".into(), "/artworks-x-t500x500.jpg".into())));
        assert_eq!(art_url("https://i.ytimg.com/vi/x/hqdefault.jpg?sqp=1#f"), Some(("i.ytimg.com".into(), "/vi/x/hqdefault.jpg?sqp=1".into())));
        for bad in [
            "http://i.scdn.co/image/x",
            "https://example.com/a.jpg",
            "https://scdn.co.evil.com/a.jpg",
            "https://evilscdn.co/a.jpg",
            "https://evilsndcdn.com/a.jpg",
            "https://user@i.scdn.co/x",
            "https://i.scdn.co:8443/x",
            "https://i.scdn.co/a b",
            "file:///C:/x.jpg",
            "http://fixture.localhost/art-1.svg",
        ] {
            assert_eq!(art_url(bad), None, "{bad}");
        }
    }

    #[test]
    fn images_known_by_their_first_bytes_and_cached_by_address() {
        assert_eq!(image_ext(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("jpg"));
        assert_eq!(image_ext(b"\x89PNG\r\n\x1a\n...."), Some("png"));
        assert_eq!(image_ext(b"RIFF\0\0\0\0WEBPVP8 "), Some("webp"));
        assert_eq!(image_ext(b"<svg xmlns"), None);
        assert_eq!(image_ext(b"<!DOCTYPE html>"), None);
        let a = art_file("https://i.scdn.co/image/1", "jpg");
        assert_eq!(a, art_file("https://i.scdn.co/image/1", "jpg"));
        assert_ne!(a, art_file("https://i.scdn.co/image/2", "jpg"));
        assert!(a.starts_with("art-") && a.ends_with(".jpg") && a.len() == 4 + 16 + 4);
    }

    #[test]
    fn notification_text_is_escaped_and_silent() {
        let x = toast_xml("Rock & <Roll> \"1\"", "AC/DC's", "Spotify", Some(r"C:\Data\cache\art-1.jpg"));
        assert!(x.contains("<text>Rock &amp; &lt;Roll&gt; &quot;1&quot;</text>"), "{x}");
        assert!(x.contains("<text>AC/DC&apos;s</text>"));
        assert!(x.contains(r#"src="file:///C:/Data/cache/art-1.jpg""#));
        assert!(x.contains(r#"<audio silent="true"/>"#));
        assert!(x.contains(r#"<text placement="attribution">Spotify</text>"#));
        let y = toast_xml("T\u{7}", " ", "YouTube Music", None);
        assert!(!y.contains("<image") && !y.contains('\u{7}') && y.matches("<text").count() == 2, "{y}");
    }

    fn np(title: &str, playing: bool, in_ad: bool) -> NowPlaying {
        NowPlaying {
            svc: Svc::Spotify,
            track: Some(Track { title: title.into(), artist: "A".into(), album: String::new(), artwork: None, link: None }),
            playing,
            position: None,
            duration: None,
            can_next: false,
            can_previous: false,
            can_seek: false,
            in_ad,
            can_skip_ad: false,
            liked: None,
        }
    }

    #[test]
    fn once_per_song_after_it_settles_and_only_when_allowed() {
        let mut p = Popup::default();
        let a = np("A", true, false);
        assert!(!p.tick(Some(&a), true, 0));
        assert!(!p.tick(Some(&a), true, SETTLE_MS - 1));
        assert!(p.tick(Some(&a), true, SETTLE_MS));
        assert!(!p.tick(Some(&a), true, SETTLE_MS + 5000), "once");
        // Pausing and playing on does not bring it back.
        assert!(!p.tick(Some(&np("A", false, false)), true, 9000));
        assert!(!p.tick(Some(&a), true, 9100));
        assert!(!p.tick(Some(&a), true, 12_000));
        // A song that starts while the window is in view is decided then, not later.
        let b = np("B", true, false);
        p.tick(Some(&b), false, 20_000);
        assert!(!p.tick(Some(&b), false, 22_000));
        assert!(!p.tick(Some(&b), true, 30_000), "minimising later shows nothing for it");
    }

    #[test]
    fn never_for_ads_skipped_songs_or_nothing() {
        let mut p = Popup::default();
        assert!(!p.tick(None, true, 0));
        let ad = np("Advertisement", true, true);
        assert!(!p.tick(Some(&ad), true, 0));
        assert!(!p.tick(Some(&ad), true, 10_000));
        // Skipping through songs faster than SETTLE_MS shows none of them.
        for (i, t) in ["A", "B", "C"].iter().enumerate() {
            assert!(!p.tick(Some(&np(t, true, false)), true, 20_000 + i as u64 * 500));
        }
        assert!(p.tick(Some(&np("C", true, false)), true, 21_000 + SETTLE_MS));
    }
}
