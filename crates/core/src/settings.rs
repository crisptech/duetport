//! The settings file: `settings.json` next to the web view profile. Saved atomically; a file we
//! cannot read is moved aside to `settings.json.bad` (not deleted) and defaults are used (see
//! `store`).

use crate::store;
use crate::svc::Svc;
pub use crate::store::LoadNote;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    /// Our light restyle of each service's page.
    pub theme: bool,
    /// Mute a service's view while it plays an ad. Off by default; never blocks or skips ads.
    pub ad_mute: bool,
    /// Ask GitHub once a day whether a newer release exists.
    pub update_check: bool,
    /// The close button hides to the tray instead of quitting.
    pub close_to_tray: bool,
    /// Keep the mini player above other windows.
    pub mini_on_top: bool,
    /// Record what plays, for Home's "Jump back in" and "Your listening". Kept on this PC only.
    pub history: bool,
    /// A Windows notification when the song changes while Duetport's window is out of sight.
    pub song_popup: bool,
    /// Duetport's own volume for each service, 0 to 1, on top of the site's own slider.
    pub ytm_volume: f64,
    pub spotify_volume: f64,
    /// The service on screen when the app last closed: "ytm" or "spotify".
    pub last_service: String,
    /// Unix seconds of the last update check.
    pub last_update_check: Option<u64>,
    /// Main window position and size, in physical pixels.
    pub window: Option<WindowBounds>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowBounds {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub maximized: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: true,
            ad_mute: false,
            update_check: true,
            close_to_tray: false,
            mini_on_top: true,
            history: true,
            song_popup: false,
            ytm_volume: 1.0,
            spotify_volume: 1.0,
            last_service: "ytm".into(),
            last_update_check: None,
            window: None,
        }
    }
}


impl Settings {
    /// Sets a boolean by the name the frame uses. Returns false for unknown names.
    pub fn set_flag(&mut self, name: &str, value: bool) -> bool {
        match name {
            "theme" => self.theme = value,
            "adMute" => self.ad_mute = value,
            "updateCheck" => self.update_check = value,
            "closeToTray" => self.close_to_tray = value,
            "miniOnTop" => self.mini_on_top = value,
            "history" => self.history = value,
            "songPopup" => self.song_popup = value,
            _ => return false,
        }
        true
    }

    pub fn load(path: &Path) -> (Settings, LoadNote) {
        let (s, note) = store::load::<Settings>(path);
        (s.map(Settings::sanitized).unwrap_or_default(), note)
    }

    pub fn volume(&self, svc: Svc) -> f64 {
        match svc {
            Svc::Ytm => self.ytm_volume,
            Svc::Spotify => self.spotify_volume,
        }
    }

    /// Sets a service's volume, kept within 0 to 1. Returns whether it changed.
    pub fn set_volume(&mut self, svc: Svc, v: f64) -> bool {
        let v = clamp_volume(v);
        let slot = match svc {
            Svc::Ytm => &mut self.ytm_volume,
            Svc::Spotify => &mut self.spotify_volume,
        };
        let changed = *slot != v;
        *slot = v;
        changed
    }

    fn sanitized(mut self) -> Settings {
        self.ytm_volume = clamp_volume(self.ytm_volume);
        self.spotify_volume = clamp_volume(self.spotify_volume);
        if !matches!(self.last_service.as_str(), "ytm" | "spotify") {
            self.last_service = "ytm".into();
        }
        if let Some(w) = self.window
            && (w.w < 200 || w.h < 150 || w.w > 20_000 || w.h > 20_000)
        {
            self.window = None;
        }
        self
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        store::save(path, self, true)
    }
}

/// 0 to 1 in steps of 1%; anything unreadable means full volume.
fn clamp_volume(v: f64) -> f64 {
    if v.is_finite() { (v.clamp(0.0, 1.0) * 100.0).round() / 100.0 } else { 1.0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn volumes_default_to_full_and_stay_in_range() {
        let mut s = Settings::default();
        assert_eq!((s.volume(Svc::Ytm), s.volume(Svc::Spotify)), (1.0, 1.0));
        assert!(s.set_volume(Svc::Spotify, 0.333));
        assert_eq!(s.volume(Svc::Spotify), 0.33);
        assert_eq!(s.volume(Svc::Ytm), 1.0, "the other service is untouched");
        assert!(!s.set_volume(Svc::Spotify, 0.33), "same value: no change");
        s.set_volume(Svc::Ytm, 7.0);
        assert_eq!(s.volume(Svc::Ytm), 1.0);
        s.set_volume(Svc::Ytm, -1.0);
        assert_eq!(s.volume(Svc::Ytm), 0.0);
        s.set_volume(Svc::Ytm, f64::NAN);
        assert_eq!(s.volume(Svc::Ytm), 1.0);

        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("settings.json");
        fs::write(&p, br#"{"ytmVolume": 4.5, "spotifyVolume": 0.4}"#).unwrap();
        let (s, _) = Settings::load(&p);
        assert_eq!((s.ytm_volume, s.spotify_volume), (1.0, 0.4), "out-of-range file value clamped");
    }

    #[test]
    fn missing_file_gives_defaults() {
        let d = tempfile::tempdir().unwrap();
        let (s, note) = Settings::load(&d.path().join("settings.json"));
        assert_eq!(s, Settings::default());
        assert_eq!(note, LoadNote::Missing);
        assert!(s.theme && !s.ad_mute && s.update_check, "defaults: theme on, ad-mute off, update check on");
    }

    #[test]
    fn round_trips() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("sub").join("settings.json");
        let s = Settings {
            ad_mute: true,
            last_service: "spotify".into(),
            window: Some(WindowBounds { x: -1200, y: 40, w: 1100, h: 700, maximized: false }),
            ..Settings::default()
        };
        s.save(&p).unwrap();
        assert_eq!(Settings::load(&p), (s, LoadNote::Loaded));
        assert!(!p.with_extension("json.tmp").exists(), "temp file renamed away");
    }

    #[test]
    fn save_replaces_an_existing_file() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("settings.json");
        Settings::default().save(&p).unwrap();
        let s = Settings { theme: false, ..Settings::default() };
        s.save(&p).unwrap();
        assert!(!Settings::load(&p).0.theme);
    }

    #[test]
    fn corrupt_file_is_moved_aside_not_deleted() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("settings.json");
        fs::write(&p, b"{ not json").unwrap();
        let (s, note) = Settings::load(&p);
        assert_eq!(s, Settings::default());
        let bad = d.path().join("settings.json.bad");
        assert_eq!(note, LoadNote::MovedAside(bad.clone()));
        assert_eq!(fs::read(&bad).unwrap(), b"{ not json");
        assert!(!p.exists());
    }

    #[test]
    fn unknown_and_missing_fields_are_tolerated() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("settings.json");
        fs::write(&p, br#"{"adMute":true,"fromTheFuture":42}"#).unwrap();
        let (s, note) = Settings::load(&p);
        assert_eq!(note, LoadNote::Loaded);
        assert!(s.ad_mute && s.theme);
    }

    #[test]
    fn bad_values_are_cleaned() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("settings.json");
        fs::write(&p, br#"{"lastService":"napster","window":{"x":0,"y":0,"w":5,"h":5,"maximized":false}}"#).unwrap();
        let (s, _) = Settings::load(&p);
        assert_eq!(s.last_service, "ytm");
        assert_eq!(s.window, None);
    }

    #[test]
    fn flags_by_frame_name() {
        let mut s = Settings::default();
        assert!(s.set_flag("adMute", true) && s.ad_mute);
        assert!(s.set_flag("theme", false) && !s.theme);
        assert!(s.set_flag("closeToTray", true) && s.close_to_tray);
        assert!(s.history, "history on by default");
        assert!(s.set_flag("history", false) && !s.history);
        assert!(!s.song_popup, "song pop-ups off by default");
        assert!(s.set_flag("songPopup", true) && s.song_popup);
        assert!(!s.set_flag("lastService", true));
    }
}
