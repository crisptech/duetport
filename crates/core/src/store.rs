//! Small JSON files next to the web view profile (settings, listening history).
//!
//! Saving writes a temporary file, flushes it to disk and renames it over the old one, so a crash
//! or power cut mid-save leaves either the old file or the new one, never half of each. A file we
//! cannot read is moved aside to `<name>.bad` (not deleted) and the caller starts fresh.

use serde::{Serialize, de::DeserializeOwned};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

/// What happened when loading, for the log.
#[derive(Debug, PartialEq, Eq)]
pub enum LoadNote {
    Loaded,
    Missing,
    /// Unreadable; moved to the given path.
    MovedAside(PathBuf),
}

/// Reads `path` as JSON. Missing gives `None`; unreadable is moved to `<file>.bad` first.
pub fn load<T: DeserializeOwned>(path: &Path) -> (Option<T>, LoadNote) {
    let bytes = match fs::read(path) {
        Ok(b) => b,
        Err(_) => return (None, LoadNote::Missing),
    };
    match serde_json::from_slice::<T>(&bytes) {
        Ok(v) => (Some(v), LoadNote::Loaded),
        Err(_) => {
            let mut bad = path.as_os_str().to_owned();
            bad.push(".bad");
            let bad = PathBuf::from(bad);
            let _ = fs::rename(path, &bad);
            (None, LoadNote::MovedAside(bad))
        }
    }
}

/// Writes `value` to `path` as pretty JSON, atomically.
pub fn save<T: Serialize>(path: &Path, value: &T, pretty: bool) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    let json = if pretty { serde_json::to_vec_pretty(value) } else { serde_json::to_vec(value) }.map_err(std::io::Error::other)?;
    {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(&json)?;
        f.sync_all()?;
    }
    fs::rename(&tmp, path)
}
