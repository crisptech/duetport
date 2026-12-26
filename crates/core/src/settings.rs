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
    /// A song its own service cannot play is looked for in the others, and played from there when
    /// the match is sure.
    pub elsewhere: bool,
    /// Show the song playing as the user's Discord status. Off by default: other people see it.
    pub discord: bool,
    /// Duetport's own volume for each service, 0 to 2 (above 1 the page's sound is boosted),
    /// on top of the site's own slider.
    pub ytm_volume: f64,
    pub spotify_volume: f64,
    pub soundcloud_volume: f64,
    /// Which services are used. One that is off is not loaded at all; at least one is on.
    pub ytm_on: bool,
    pub spotify_on: bool,
    pub soundcloud_on: bool,
    /// The service on screen when the app last closed (`Svc::key`).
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
            elsewhere: true,
            discord: false,
            ytm_volume: 1.0,
            spotify_volume: 1.0,
            soundcloud_volume: 1.0,
            ytm_on: true,
            spotify_on: true,
            soundcloud_on: true,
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
            "elsewhere" => self.elsewhere = value,
            "discord" => self.discord = value,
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
            Svc::SoundCloud => self.soundcloud_volume,
        }
    }

    pub fn is_on(&self, svc: Svc) -> bool {
        match svc {
            Svc::Ytm => self.ytm_on,
            Svc::Spotify => self.spotify_on,
            Svc::SoundCloud => self.soundcloud_on,
        }
    }

    /// Switches a service on or off. Returns whether it changed: the last one stays on.
    pub fn set_on(&mut self, svc: Svc, on: bool) -> bool {
        if self.is_on(svc) == on || (!on && !svc.others().any(|s| self.is_on(s))) {
            return false;
        }
        match svc {
            Svc::Ytm => self.ytm_on = on,
            Svc::Spotify => self.spotify_on = on,
            Svc::SoundCloud => self.soundcloud_on = on,
        }
        true
    }

    /// Sets a service's volume, kept within 0 to [`MAX_VOLUME`]. Returns whether it changed.
    pub fn set_volume(&mut self, svc: Svc, v: f64) -> bool {
        let v = clamp_volume(v);
        let slot = match svc {
            Svc::Ytm => &mut self.ytm_volume,
            Svc::Spotify => &mut self.spotify_volume,
            Svc::SoundCloud => &mut self.soundcloud_volume,
        };
        let changed = *slot != v;
        *slot = v;
        changed
    }

    fn sanitized(mut self) -> Settings {
        self.ytm_volume = clamp_volume(self.ytm_volume);
        self.spotify_volume = clamp_volume(self.spotify_volume);
        self.soundcloud_volume = clamp_volume(self.soundcloud_volume);
        if !Svc::ALL.into_iter().any(|s| self.is_on(s)) {
            (self.ytm_on, self.spotify_on, self.soundcloud_on) = (true, true, true);
        }
        if !Svc::from_key(&self.last_service).is_some_and(|s| self.is_on(s)) {
            let first = Svc::ALL.into_iter().find(|s| self.is_on(*s)).unwrap_or(Svc::Ytm);
            self.last_service = first.key().into();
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

/// The loudest a service goes: twice its own level.
pub const MAX_VOLUME: f64 = 2.0;

/// 0 to [`MAX_VOLUME`] in steps of 1%; anything unreadable means the site's own level (1).
fn clamp_volume(v: f64) -> f64 {
    if v.is_finite() { (v.clamp(0.0, MAX_VOLUME) * 100.0).round() / 100.0 } else { 1.0 }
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
        assert!(s.set_volume(Svc::Ytm, 1.5), "above 100%: a boost");
        assert_eq!(s.volume(Svc::Ytm), 1.5);
        s.set_volume(Svc::Ytm, 7.0);
        assert_eq!(s.volume(Svc::Ytm), 2.0);
        s.set_volume(Svc::Ytm, -1.0);
        assert_eq!(s.volume(Svc::Ytm), 0.0);
        s.set_volume(Svc::Ytm, f64::NAN);
        assert_eq!(s.volume(Svc::Ytm), 1.0);

        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("settings.json");
        fs::write(&p, br#"{"ytmVolume": 4.5, "spotifyVolume": 0.4}"#).unwrap();
        let (s, _) = Settings::load(&p);
        assert_eq!((s.ytm_volume, s.spotify_volume), (2.0, 0.4), "out-of-range file value clamped");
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
    fn a_file_saved_by_0_7_0_loads_with_soundcloud_on() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("settings.json");
        let old = r#"{"theme":false,"adMute":true,"updateCheck":false,"closeToTray":true,"miniOnTop":false,"history":false,"songPopup":true,
            "ytmVolume":0.8,"spotifyVolume":0.4,"lastService":"spotify","lastUpdateCheck":17,"window":{"x":1,"y":2,"w":1100,"h":700,"maximized":true}}"#;
        fs::write(&p, old).unwrap();
        let (s, note) = Settings::load(&p);
        assert_eq!(note, LoadNote::Loaded);
        let want = Settings {
            theme: false,
            ad_mute: true,
            update_check: false,
            close_to_tray: true,
            mini_on_top: false,
            history: false,
            song_popup: true,
            ytm_volume: 0.8,
            spotify_volume: 0.4,
            last_service: "spotify".into(),
            last_update_check: Some(17),
            window: Some(WindowBounds { x: 1, y: 2, w: 1100, h: 700, maximized: true }),
            ..Settings::default()
        };
        assert_eq!(s, want);
        assert!(s.is_on(Svc::SoundCloud) && s.volume(Svc::SoundCloud) == 1.0);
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
        assert!(s.elsewhere && s.set_flag("elsewhere", false) && !s.elsewhere, "on by default");
        assert!(s.set_flag("songPopup", true) && s.song_popup);
        assert!(!s.discord, "Discord status off by default");
        assert!(s.set_flag("discord", true) && s.discord);
        assert!(!s.set_flag("lastService", true));
    }
}
