//! What Duetport shows as the user's Discord status, and when it changes. Only a song playing in
//! Duetport is shown: never an ad, and nothing while paused. Sending it is the app's part.

use crate::popup::art_url;
use crate::state::NowPlaying;
use crate::svc::Svc;
use serde_json::{Value, json};

/// Duetport's application on Discord (public, like a client name; not a secret).
pub const APP_ID: &str = "1584707911668604990";

/// A song must play this long before it is shown (skipping through songs sends nothing).
pub const SETTLE_MS: u64 = 1500;
/// Not playing for this long clears the status. A hand-off between services takes up to 4 s.
pub const IDLE_MS: u64 = 5000;
/// Discord takes 5 changes in 20 s; a song is never sent sooner than this after the last change.
pub const GAP_MS: u64 = 4000;
/// The progress bar is sent again when it is off by more than this (a jump, a stall, a replay).
const DRIFT_MS: u64 = 2500;

/// Discord's limits for a line of text and for a picture's address.
const TEXT_MAX: usize = 128;
const ART_MAX: usize = 256;

#[derive(Clone, Debug, PartialEq)]
pub enum Update {
    Show(Value),
    Clear,
}

#[derive(Clone, Debug, PartialEq)]
struct Card {
    svc: Svc,
    title: String,
    artist: String,
    album: String,
    art: Option<String>,
    /// Unix ms.
    start: u64,
    end: Option<u64>,
}

impl Card {
    fn of(n: &NowPlaying, unix_ms: u64) -> Option<Card> {
        let t = n.track.as_ref()?;
        if !n.playing || n.in_ad || t.title.trim().is_empty() {
            return None;
        }
        let ms = |s: f64| (s.is_finite() && s > 0.0).then_some((s * 1000.0) as u64);
        let start = unix_ms.saturating_sub(n.position.and_then(ms).unwrap_or(0));
        Some(Card {
            svc: n.svc,
            title: t.title.clone(),
            artist: t.artist.clone(),
            album: t.album.clone(),
            art: t.artwork.as_deref().and_then(art_url).map(|(host, path)| format!("https://{host}{path}")).filter(|u| u.len() <= ART_MAX),
            start,
            end: n.duration.and_then(ms).map(|d| start + d),
        })
    }

    fn same_song(&self, o: &Card) -> bool {
        self.svc == o.svc && self.title == o.title && self.artist == o.artist
    }

    /// Same song, same picture and album, and the progress bar still right.
    fn holds(&self, o: &Card) -> bool {
        let near = |a: u64, b: u64| a.abs_diff(b) <= DRIFT_MS;
        let ends = match (self.end, o.end) {
            (Some(a), Some(b)) => near(a, b),
            (a, b) => a == b,
        };
        self.same_song(o) && self.album == o.album && self.art == o.art && near(self.start, o.start) && ends
    }

    /// Discord's activity object. 2 = "Listening to"; status_display_type 2 = the song's title is
    /// what the member list shows.
    fn activity(&self) -> Value {
        let on = format!("on {}", self.svc.label());
        let mut a = json!({
            "type": 2,
            "status_display_type": 2,
            "details": line(&self.title),
            "timestamps": { "start": self.start },
            "assets": { "large_text": line(&if self.album.trim().is_empty() { on.clone() } else { format!("{} \u{b7} {on}", cut(self.album.trim(), TEXT_MAX - on.len() - 3)) }) },
            "instance": false,
        });
        if !self.artist.trim().is_empty() {
            a["state"] = json!(line(&self.artist));
        }
        if let Some(e) = self.end {
            a["timestamps"]["end"] = json!(e);
        }
        if let Some(u) = &self.art {
            a["assets"]["large_image"] = json!(u);
        }
        a
    }
}

/// At most `max` UTF-16 units, cut with an ellipsis.
fn cut(s: &str, max: usize) -> String {
    if s.encode_utf16().count() <= max {
        return s.to_string();
    }
    let mut n = 1;
    let mut out: String = s.chars().take_while(|c| { n += c.len_utf16(); n <= max }).collect();
    out.truncate(out.trim_end().len());
    out.push('\u{2026}');
    out
}

/// A line Discord accepts: 2 to 128 long. A one-letter title gets an invisible second character.
fn line(s: &str) -> String {
    let s: String = s.trim().chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let mut s = cut(&s, TEXT_MAX);
    if s.encode_utf16().count() < 2 {
        s.push('\u{200b}');
    }
    s
}

#[derive(Clone, Debug, Default)]
pub struct Presence {
    /// What the status shows now.
    shown: Option<Card>,
    /// The song waiting to be shown and since when it plays.
    seen: Option<(Card, u64)>,
    /// Since when nothing plays, while something is still shown.
    idle: Option<u64>,
    last_change: Option<u64>,
}

impl Presence {
    /// Called on every tick while the setting is on. `now_ms` is any steady clock, `unix_ms` the
    /// time of day.
    pub fn tick(&mut self, np: Option<&NowPlaying>, now_ms: u64, unix_ms: u64) -> Option<Update> {
        let Some(card) = np.and_then(|n| Card::of(n, unix_ms)) else {
            self.seen = None;
            self.shown.as_ref()?;
            let since = *self.idle.get_or_insert(now_ms);
            let ad = np.is_some_and(|n| n.in_ad);
            if !ad && now_ms.saturating_sub(since) < IDLE_MS {
                return None;
            }
            (self.shown, self.idle, self.last_change) = (None, None, Some(now_ms));
            return Some(Update::Clear);
        };
        self.idle = None;
        if self.shown.as_ref().is_some_and(|s| s.holds(&card)) {
            self.seen = None;
            return None;
        }
        // A new song first has to stay; the same one only needs its bar put right.
        if !self.shown.as_ref().is_some_and(|s| s.same_song(&card)) {
            match &self.seen {
                Some((c, since)) if c.same_song(&card) => {
                    if now_ms.saturating_sub(*since) < SETTLE_MS {
                        return None;
                    }
                }
                _ => {
                    self.seen = Some((card, now_ms));
                    return None;
                }
            }
        }
        if self.last_change.is_some_and(|t| now_ms.saturating_sub(t) < GAP_MS) {
            return None;
        }
        self.seen = None;
        self.last_change = Some(now_ms);
        let a = card.activity();
        self.shown = Some(card);
        Some(Update::Show(a))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::Track;

    const T0: u64 = 1_800_000_000_000;

    fn np(title: &str, pos: f64) -> NowPlaying {
        NowPlaying {
            svc: Svc::Spotify,
            track: Some(Track {
                title: title.into(),
                artist: "Artist".into(),
                album: "Album".into(),
                artwork: Some("https://i.scdn.co/image/1".into()),
                link: None,
            }),
            playing: true,
            position: Some(pos),
            duration: Some(200.0),
            can_next: true,
            can_previous: true,
            can_seek: true,
            in_ad: false,
            can_skip_ad: false,
            liked: None,
        }
    }

    /// Ticks every 250 ms from `from` to `to` (ms) with `f(ms)` playing; the changes sent and when.
    fn run(p: &mut Presence, from: u64, to: u64, f: impl Fn(u64) -> Option<NowPlaying>) -> Vec<(u64, Update)> {
        (from..=to).step_by(250).filter_map(|t| p.tick(f(t).as_ref(), t, T0 + t).map(|u| (t, u))).collect()
    }

    fn secs(ms: u64) -> f64 {
        ms as f64 / 1000.0
    }

    fn title(u: &Update) -> String {
        match u {
            Update::Show(v) => v["details"].as_str().unwrap().into(),
            Update::Clear => "clear".into(),
        }
    }

    #[test]
    fn a_song_is_shown_once_with_its_details_and_progress() {
        let mut p = Presence::default();
        let got = run(&mut p, 0, 60_000, |t| Some(np("Song", 10.0 + secs(t))));
        assert_eq!(got.len(), 1, "{got:?}");
        assert_eq!(got[0].0, SETTLE_MS);
        let want = json!({
            "type": 2, "status_display_type": 2, "details": "Song", "state": "Artist", "instance": false,
            "timestamps": { "start": T0 - 10_000, "end": T0 + 190_000 },
            "assets": { "large_image": "https://i.scdn.co/image/1", "large_text": "Album \u{b7} on Spotify" },
        });
        assert_eq!(got[0].1, Update::Show(want));
    }

    #[test]
    fn a_pause_clears_it_and_a_short_gap_between_songs_does_not() {
        let mut p = Presence::default();
        run(&mut p, 0, 10_000, |t| Some(np("One", secs(t))));
        let paused = |_| Some(NowPlaying { playing: false, ..np("One", 10.0) });
        assert!(run(&mut p, 10_250, 14_000, paused).is_empty());
        let got = run(&mut p, 14_250, 20_000, |t| Some(np("Two", secs(t - 14_250))));
        assert_eq!(got.iter().map(|g| title(&g.1)).collect::<Vec<_>>(), ["Two"]);
        let got = run(&mut p, 20_250, 60_000, paused);
        assert_eq!(got, [(20_250 + IDLE_MS, Update::Clear)], "cleared once");
        assert!(run(&mut p, 60_250, 70_000, |_| None).is_empty(), "already clear");
    }

    #[test]
    fn an_ad_clears_it_at_once_and_is_never_shown() {
        let mut p = Presence::default();
        let ad = |_| Some(NowPlaying { in_ad: true, ..np("Buy this", 1.0) });
        assert!(run(&mut p, 0, 10_000, ad).is_empty());
        run(&mut p, 10_250, 20_000, |t| Some(np("One", secs(t - 10_250))));
        assert_eq!(run(&mut p, 20_250, 50_000, ad), [(20_250, Update::Clear)]);
        let got = run(&mut p, 50_250, 55_000, |t| Some(np("One", secs(t - 40_250))));
        assert_eq!(got.iter().map(|g| title(&g.1)).collect::<Vec<_>>(), ["One"], "back after the ad");
    }

    #[test]
    fn skipping_through_songs_stays_within_discords_limit() {
        // A new song every 2 s for a minute, each long enough to settle.
        let mut p = Presence::default();
        let got = run(&mut p, 0, 60_000, |t| Some(np(&format!("Song {}", t / 2000), secs(t % 2000))));
        assert!(got.len() >= 5, "{}", got.len());
        for w in got.windows(6) {
            assert!(w[5].0 - w[0].0 >= 20_000, "6 changes in {} ms", w[5].0 - w[0].0);
        }
        // Faster than a song settles: nothing at all.
        let mut p = Presence::default();
        assert!(run(&mut p, 0, 20_000, |t| Some(np(&format!("Song {}", t / 1000), 0.0))).is_empty());
    }

    #[test]
    fn a_jump_puts_the_progress_bar_right_and_jitter_does_not() {
        let mut p = Presence::default();
        let got = run(&mut p, 0, 30_000, |t| Some(np("Song", secs(t) + if t % 500 == 0 { 0.9 } else { 0.0 })));
        assert_eq!(got.len(), 1, "{got:?}");
        let got = run(&mut p, 30_250, 40_000, |t| Some(np("Song", 100.0 + secs(t))));
        assert_eq!(got.len(), 1, "{got:?}");
        let Update::Show(v) = &got[0].1 else { panic!("{got:?}") };
        assert_eq!(v["timestamps"]["start"], json!(T0 - 100_000));
    }

    #[test]
    fn a_song_without_length_album_or_artist_leaves_those_out() {
        let mut n = np("X", f64::NAN);
        n.duration = Some(f64::INFINITY);
        n.svc = Svc::SoundCloud;
        n.track = Some(Track { title: "X".into(), artwork: Some("http://fixture.localhost/art-1.svg".into()), ..Default::default() });
        let a = Card::of(&n, T0).unwrap().activity();
        assert_eq!(a["timestamps"], json!({ "start": T0 }));
        assert_eq!(a["assets"], json!({ "large_text": "on SoundCloud" }), "a picture from elsewhere is not sent");
        assert!(a.get("state").is_none());
        assert_eq!(a["details"], "X\u{200b}", "Discord wants 2 characters");
    }

    #[test]
    fn long_and_odd_text_fits_discords_limits() {
        for s in ["a".repeat(500), "\u{1f3b5}".repeat(200), format!("  line\nbreak {}", "word ".repeat(60))] {
            let l = line(&s);
            let n = l.encode_utf16().count();
            assert!((2..=TEXT_MAX).contains(&n) && l.ends_with('\u{2026}') && !l.contains('\n'), "{n} {l}");
        }
        let mut n = np("Song", 0.0);
        n.track.as_mut().unwrap().album = "b".repeat(300);
        n.track.as_mut().unwrap().artwork = Some(format!("https://i.scdn.co/{}", "c".repeat(300)));
        let a = Card::of(&n, T0).unwrap().activity();
        let t = a["assets"]["large_text"].as_str().unwrap();
        assert!(t.encode_utf16().count() <= TEXT_MAX && t.ends_with("\u{2026} \u{b7} on Spotify"), "{t}");
        assert!(a["assets"].get("large_image").is_none(), "an address Discord would refuse");
    }
}
