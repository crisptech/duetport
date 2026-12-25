//! The one browser-argument string shared by every web view.
//!
//! Passing arguments replaces wry's defaults, so they are re-added here.

pub const WRY_DEFAULT_DISABLED: [&str; 3] = ["msWebOOUI", "msPdfOOUI", "msSmartScreenProtection"];

/// Chromium lets a page that has been hidden for 5 minutes run its timers only once a minute.
/// SoundCloud feeds its player by timer, so it went silent for half of every minute; the queue's
/// hand-off waited on it too. Hidden pages keep the usual once-a-second limit.
const MINUTE_TIMERS: &str = "IntensiveWakeUpThrottling";

/// Chromium runs a hidden page's process at Windows' lowest priority, so anything else that keeps
/// the CPU busy goes first and the page stalls. Services are hidden most of the time here and
/// still have to answer searches and hand songs over, so every page keeps normal priority.
const KEEP_PRIORITY: &str = "--disable-renderer-backgrounding";

/// `keep_media_keys` leaves WebView2's own media-key handling on (a debugging aid: it brings
/// back a second media-controls entry).
pub fn browser_args(keep_media_keys: bool) -> String {
    let mut disabled: Vec<&str> = WRY_DEFAULT_DISABLED.to_vec();
    disabled.push(MINUTE_TIMERS);
    if !keep_media_keys {
        disabled.push("HardwareMediaKeyHandling");
    }
    format!("--disable-features={} --autoplay-policy=no-user-gesture-required {KEEP_PRIORITY}", disabled.join(","))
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
        assert!(a.contains("IntensiveWakeUpThrottling"), "SoundCloud stalls while hidden without this");
        assert!(a.contains("--autoplay-policy=no-user-gesture-required"));
        assert!(a.contains("--disable-renderer-backgrounding"), "hidden services stall on a busy PC without this");
        assert_eq!(a.matches("--disable-features=").count(), 1, "one merged flag: {a}");
    }

    #[test]
    fn debug_flag_keeps_media_keys() {
        assert!(!browser_args(true).contains("HardwareMediaKeyHandling"));
    }
}
