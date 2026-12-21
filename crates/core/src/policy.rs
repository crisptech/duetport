//! Ad detection and mute decisions. The app never blocks, skips or speeds up ads by itself: the
//! ad-mute setting only mutes that service's view while the ad plays, and the Skip ad button only
//! acts when the service offers its own Skip button and the user clicks: it tries that button,
//! and if the site ignores the press it brings the site's page up so the user presses Skip there.

use crate::protocol::Track;
use crate::svc::Svc;

/// SoundCloud and YouTube Music mark their ads in the page (the hint). Spotify's also show as metadata titled "Advertisement" with no artist (seen 2026-12-16).
pub fn is_ad(svc: Svc, meta: Option<&Track>, page_hint: bool) -> bool {
    if page_hint {
        return true;
    }
    match (svc, meta) {
        (Svc::Spotify, Some(t)) => t.title.eq_ignore_ascii_case("advertisement") && t.artist.is_empty(),
        _ => false,
    }
}

/// A view is muted when the user muted it, or when ad-mute is on and an ad is playing.
pub fn desired_mute(user_muted: bool, ad_mute_enabled: bool, in_ad: bool) -> bool {
    user_muted || (ad_mute_enabled && in_ad)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(title: &str, artist: &str) -> Track {
        Track { title: title.into(), artist: artist.into(), ..Default::default() }
    }

    #[test]
    fn spotify_ad_from_metadata() {
        assert!(is_ad(Svc::Spotify, Some(&t("Advertisement", "")), false));
        assert!(!is_ad(Svc::Spotify, Some(&t("Advertisement", "Some Band")), false), "a song called Advertisement");
        assert!(!is_ad(Svc::Spotify, Some(&t("NUMB", "XXXTENTACION")), false));
        assert!(!is_ad(Svc::Spotify, None, false));
    }

    #[test]
    fn ytm_ad_only_from_page_hint() {
        // YTM ads carry the advertiser as artist, so metadata alone cannot tell.
        assert!(!is_ad(Svc::Ytm, Some(&t("The Right Perspective", "Meineke Car Care Centers, Inc.")), false));
        assert!(is_ad(Svc::Ytm, Some(&t("The Right Perspective", "Meineke Car Care Centers, Inc.")), true));
        assert!(!is_ad(Svc::Ytm, Some(&t("Advertisement", "")), false));
    }

    #[test]
    fn soundcloud_ad_only_from_page_hint() {
        // While an ad plays, the metadata is still the last song's.
        assert!(!is_ad(Svc::SoundCloud, Some(&t("Last Song", "Band")), false));
        assert!(is_ad(Svc::SoundCloud, Some(&t("Last Song", "Band")), true));
    }

    #[test]
    fn mute_truth_table() {
        assert!(!desired_mute(false, false, false));
        assert!(!desired_mute(false, false, true), "ad-mute off: ads play out loud");
        assert!(!desired_mute(false, true, false));
        assert!(desired_mute(false, true, true));
        assert!(desired_mute(true, false, false));
        assert!(desired_mute(true, true, false), "user mute survives the ad ending");
    }
}
