//! The services and where each one lives.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Svc {
    Ytm,
    Spotify,
    SoundCloud,
}

/// One value per service, indexed by `Svc::idx`.
pub type PerSvc<T> = [T; Svc::COUNT];

impl Svc {
    pub const COUNT: usize = 3;
    /// In the order they are shown.
    pub const ALL: PerSvc<Svc> = [Svc::Ytm, Svc::Spotify, Svc::SoundCloud];

    pub fn key(self) -> &'static str {
        match self {
            Svc::Ytm => "ytm",
            Svc::Spotify => "spotify",
            Svc::SoundCloud => "soundcloud",
        }
    }

    pub fn from_key(s: &str) -> Option<Svc> {
        match s {
            "ytm" => Some(Svc::Ytm),
            "spotify" => Some(Svc::Spotify),
            "soundcloud" => Some(Svc::SoundCloud),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Svc::Ytm => "YouTube Music",
            Svc::Spotify => "Spotify",
            Svc::SoundCloud => "SoundCloud",
        }
    }

    pub fn idx(self) -> usize {
        match self {
            Svc::Ytm => 0,
            Svc::Spotify => 1,
            Svc::SoundCloud => 2,
        }
    }

    /// Every service but this one.
    pub fn others(self) -> impl Iterator<Item = Svc> {
        Svc::ALL.into_iter().filter(move |s| *s != self)
    }
}

/// Where a service is loaded from and which hosts may talk to us.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceConfig {
    pub svc: Svc,
    pub url: String,
    /// Hosts whose top-level pages may send messages and receive the adapter.
    pub hosts: Vec<String>,
    /// Hosts that may open as sign-in popups.
    pub popup_hosts: Vec<String>,
    /// Real services are https only; the local fixture is served over http://*.localhost.
    pub https_only: bool,
}

impl ServiceConfig {
    pub fn real(svc: Svc) -> Self {
        let (url, hosts, popups): (&str, &[&str], &[&str]) = match svc {
            Svc::Ytm => (
                "https://music.youtube.com/",
                &["music.youtube.com"],
                &["accounts.google.com", "accounts.youtube.com", "www.youtube.com", "consent.youtube.com", "consent.google.com"],
            ),
            Svc::Spotify => (
                "https://open.spotify.com/",
                &["open.spotify.com"],
                &["accounts.spotify.com", "challenge.spotify.com", "www.spotify.com"],
            ),
            Svc::SoundCloud => (
                "https://soundcloud.com/",
                &["soundcloud.com"],
                &["secure.soundcloud.com", "soundcloud.com", "accounts.google.com", "appleid.apple.com", "www.facebook.com"],
            ),
        };
        ServiceConfig {
            svc,
            url: url.into(),
            hosts: hosts.iter().map(|s| s.to_string()).collect(),
            popup_hosts: popups.iter().map(|s| s.to_string()).collect(),
            https_only: true,
        }
    }

    /// The local stand-in page used by tests and `--fixture`.
    pub fn fixture(svc: Svc) -> Self {
        ServiceConfig {
            svc,
            // Served at the root like the real sites, so "on the home page" means the same thing.
            url: format!("http://fixture.localhost/?svc={}", svc.key()),
            hosts: vec!["fixture.localhost".into()],
            popup_hosts: vec![],
            https_only: false,
        }
    }
}
