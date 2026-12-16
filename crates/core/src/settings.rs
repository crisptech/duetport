//! The settings file: `settings.json` next to the web view profile.
//!
//! Saving writes a temporary file, flushes it to disk and renames it over the old one, so a crash
//! or power cut mid-save leaves either the old file or the new one, never half of each. A file we
//! cannot read is moved aside to `settings.json.bad` (not deleted) and defaults are used.

use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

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
            last_service: "ytm".into(),
            last_update_check: None,
            window: None,
        }
    }
}

/// What happened when loading, for the log.
#[derive(Debug, PartialEq, Eq)]
pub enum LoadNote {
    Loaded,
    Missing,
    /// Unreadable; moved to the given path.
    MovedAside(PathBuf),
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
            _ => return false,
        }
        true
    }

    pub fn load(path: &Path) -> (Settings, LoadNote) {
        let bytes = match fs::read(path) {
            Ok(b) => b,
            Err(_) => return (Settings::default(), LoadNote::Missing),
        };
        match serde_json::from_slice::<Settings>(&bytes) {
            Ok(s) => (s.sanitized(), LoadNote::Loaded),
            Err(_) => {
                let bad = path.with_extension("json.bad");
                let _ = fs::rename(path, &bad);
                (Settings::default(), LoadNote::MovedAside(bad))
            }
        }
    }

    fn sanitized(mut self) -> Settings {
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
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        let json = serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?;
        {
            let mut f = fs::File::create(&tmp)?;
            f.write_all(&json)?;
            f.sync_all()?;
        }
        fs::rename(&tmp, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert!(!s.set_flag("lastService", true));
    }
}
