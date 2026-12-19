//! The sleep timer: pause after a set time, or at the end of the song playing. Not kept across
//! restarts. A timer that runs out during an ad waits for the ad to end (ads are never paused
//! or cut by Duetport).

use serde_json::{Value, json};

/// What the user picked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SleepSet {
    Off,
    Mins(u32),
    EndOfSong,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sleep {
    #[default]
    Off,
    /// Pause at this time, in the app's millisecond clock.
    At(u64),
    EndOfSong,
}

impl Sleep {
    pub fn set(s: SleepSet, now_ms: u64) -> Sleep {
        match s {
            SleepSet::Off => Sleep::Off,
            SleepSet::Mins(m) => Sleep::At(now_ms + u64::from(m) * 60_000),
            SleepSet::EndOfSong => Sleep::EndOfSong,
        }
    }

    /// The timer ran out and nothing stands in the way (an ad plays out first).
    pub fn due(&self, now_ms: u64, in_ad: bool) -> bool {
        matches!(self, Sleep::At(t) if now_ms >= *t) && !in_ad
    }

    /// The pages should hold the song at its end.
    pub fn wants_hold(&self) -> bool {
        *self == Sleep::EndOfSong
    }

    /// Seconds left, rounded up.
    pub fn left_s(&self, now_ms: u64) -> Option<u64> {
        match self {
            Sleep::At(t) => Some(t.saturating_sub(now_ms).div_ceil(1000)),
            _ => None,
        }
    }

    pub fn to_json(&self, now_ms: u64) -> Value {
        json!({
            "mode": match self { Sleep::Off => "off", Sleep::At(_) => "timer", Sleep::EndOfSong => "end" },
            "left": self.left_s(now_ms),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_timer_runs_out_but_waits_for_an_ad() {
        let s = Sleep::set(SleepSet::Mins(15), 1000);
        assert_eq!(s, Sleep::At(1000 + 900_000));
        assert_eq!(s.left_s(1000), Some(900));
        assert_eq!(s.left_s(1001), Some(900), "rounded up");
        assert!(!s.due(900_999, false));
        assert!(s.due(901_000, false));
        assert!(!s.due(901_000, true), "an ad plays out first");
        assert!(s.due(931_000, false));
        assert!(!s.wants_hold());
        assert_eq!(s.to_json(1000), json!({ "mode": "timer", "left": 900 }));
    }

    #[test]
    fn end_of_song_holds_and_off_does_nothing() {
        let e = Sleep::set(SleepSet::EndOfSong, 0);
        assert!(e.wants_hold() && !e.due(u64::MAX, false));
        assert_eq!(e.to_json(0), json!({ "mode": "end", "left": null }));
        let o = Sleep::set(SleepSet::Off, 0);
        assert!(!o.wants_hold() && !o.due(u64::MAX, false) && o.left_s(0).is_none());
    }
}
