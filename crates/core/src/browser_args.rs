//! The one browser-argument string shared by every web view.
//!
//! Passing arguments replaces wry's defaults, so they are re-added here.

pub const WRY_DEFAULT_DISABLED: [&str; 3] = ["msWebOOUI", "msPdfOOUI", "msSmartScreenProtection"];

/// `keep_media_keys` leaves WebView2's own media-key handling on (a debugging aid: it brings
/// back a second media-controls entry).
pub fn browser_args(keep_media_keys: bool) -> String {
    let mut disabled: Vec<&str> = WRY_DEFAULT_DISABLED.to_vec();
    if !keep_media_keys {
        disabled.push("HardwareMediaKeyHandling");
    }
    format!("--disable-features={} --autoplay-policy=no-user-gesture-required", disabled.join(","))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_wry_defaults_and_turns_off_media_keys() {
        let a = browser_args(false);
        for f in WRY_DEFAULT_DISABLED {
            assert!(a.contains(f), "{f} missing from {a}");
        }
        assert!(a.contains("HardwareMediaKeyHandling"));
        assert!(a.contains("--autoplay-policy=no-user-gesture-required"));
        assert_eq!(a.matches("--disable-features=").count(), 1, "one merged flag: {a}");
    }

    #[test]
    fn debug_flag_keeps_media_keys() {
        assert!(!browser_args(true).contains("HardwareMediaKeyHandling"));
    }
}
