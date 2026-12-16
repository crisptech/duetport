//! A small local log file (`logs\duetport.log` in the data folder). It records app events, never
//! page URLs with their query strings, track titles or anything typed into the services.

use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    path::Path,
    sync::{Mutex, OnceLock},
    time::Instant,
};

static LOG: OnceLock<Mutex<(File, Instant)>> = OnceLock::new();
const MAX_BYTES: u64 = 1024 * 1024;

pub fn init(dir: &Path) {
    let _ = fs::create_dir_all(dir);
    let path = dir.join("duetport.log");
    if fs::metadata(&path).map(|m| m.len() > MAX_BYTES).unwrap_or(false) {
        let _ = fs::rename(&path, dir.join("duetport.old.log"));
    }
    if let Ok(f) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = LOG.set(Mutex::new((f, Instant::now())));
    }
}

pub fn log(msg: impl AsRef<str>) {
    let Some(m) = LOG.get() else { return };
    let Ok(mut g) = m.lock() else { return };
    let line = format!(
        "{} +{:>8.2}s {}\n",
        chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f"),
        g.1.elapsed().as_secs_f64(),
        msg.as_ref()
    );
    let _ = g.0.write_all(line.as_bytes());
    #[cfg(debug_assertions)]
    eprint!("{line}");
}

/// scheme://host/path without query or fragment (sign-in URLs carry tokens).
pub fn redact(url: &str) -> &str {
    &url[..url.find(['?', '#']).unwrap_or(url.len())]
}
