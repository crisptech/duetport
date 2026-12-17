//! Playback state for both services and which one owns the now-playing bar.
//!
//! Rules:
//! - A service "plays" only when its own media element plays in our window. Metadata alone does
//!   not count: Spotify's idle web player mirrors whatever the desktop app plays over Connect.
//! - The service that started playing last owns the bar, the media keys and the tray. It keeps
//!   ownership while paused, so play resumes it.
//! - Starting one service pauses the other.
//! - Mute = the user's mute, or ad-mute while an ad plays (see `policy`).

use crate::policy;
use crate::protocol::{PageMsg, Track};
use crate::svc::Svc;
use serde_json::{Value, json};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SvcState {
    pub loaded: bool,
    pub meta: Option<Track>,
    pub actions: Vec<String>,
    pub playing: bool,
    pub position: Option<f64>,
    pub duration: Option<f64>,
    /// When `position` was reported, in the caller's millisecond clock.
    pub pos_at_ms: u64,
    pub ad_hint: bool,
    pub user_muted: bool,
    /// The mute state last applied to the view.
    pub muted: bool,
    pub signed_in: Option<bool>,
    pub theme_applied: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Ask this service's page to pause.
    Pause(Svc),
    /// Apply this mute state to the view.
    SetMuted(Svc, bool),
    /// Something the UI shows changed.
    Changed,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NowPlaying {
    pub svc: Svc,
    pub track: Option<Track>,
    pub playing: bool,
    pub position: Option<f64>,
    pub duration: Option<f64>,
    pub can_next: bool,
    pub can_previous: bool,
    pub in_ad: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Player {
    svcs: [SvcState; 2],
    owner: Option<Svc>,
    pub shown: Svc,
    ad_mute: bool,
}

impl Player {
    pub fn new(shown: Svc, ad_mute: bool) -> Self {
        Player { svcs: Default::default(), owner: None, shown, ad_mute }
    }

    pub fn get(&self, svc: Svc) -> &SvcState {
        &self.svcs[svc.idx()]
    }

    fn get_mut(&mut self, svc: Svc) -> &mut SvcState {
        &mut self.svcs[svc.idx()]
    }

    pub fn owner(&self) -> Option<Svc> {
        self.owner
    }

    pub fn ad_mute(&self) -> bool {
        self.ad_mute
    }

    pub fn in_ad(&self, svc: Svc) -> bool {
        let s = self.get(svc);
        policy::is_ad(svc, s.meta.as_ref(), s.ad_hint)
    }

    /// Applies one message from a service page.
    pub fn page(&mut self, svc: Svc, msg: PageMsg, now_ms: u64) -> Vec<Effect> {
        let before = self.clone();
        let mut fx = Vec::new();
        let s = self.get_mut(svc);
        match msg {
            PageMsg::Ready => {
                // A fresh document: nothing from the old one is true any more.
                let keep = (s.user_muted, s.muted);
                *s = SvcState { loaded: true, user_muted: keep.0, muted: keep.1, ..Default::default() };
            }
            PageMsg::Meta(m) => s.meta = m,
            PageMsg::Actions(a) => s.actions = a,
            PageMsg::Playback { playing, t, d } => {
                let started = playing && !s.playing;
                s.playing = playing;
                if t.is_some() {
                    s.position = t;
                    s.pos_at_ms = now_ms;
                }
                if d.is_some() {
                    s.duration = d;
                }
                if started {
                    self.owner = Some(svc);
                    if self.get(svc.other()).playing {
                        fx.push(Effect::Pause(svc.other()));
                    }
                }
            }
            PageMsg::AdHint(h) => s.ad_hint = h,
            PageMsg::SignedIn(v) => s.signed_in = v,
            PageMsg::Theme(v) => s.theme_applied = v,
            // Search traffic is the app's business, not playback state.
            PageMsg::Results { .. } | PageMsg::SearchKey => {}
        }
        fx.extend(self.mute_effects());
        if *self != before {
            fx.push(Effect::Changed);
        }
        fx
    }

    pub fn toggle_user_mute(&mut self, svc: Svc) -> Vec<Effect> {
        let s = self.get_mut(svc);
        s.user_muted = !s.user_muted;
        let mut fx = self.mute_effects();
        fx.push(Effect::Changed);
        fx
    }

    pub fn set_ad_mute(&mut self, on: bool) -> Vec<Effect> {
        self.ad_mute = on;
        let mut fx = self.mute_effects();
        fx.push(Effect::Changed);
        fx
    }

    fn mute_effects(&mut self) -> Vec<Effect> {
        let mut fx = Vec::new();
        for svc in Svc::ALL {
            let want = policy::desired_mute(self.get(svc).user_muted, self.ad_mute, self.in_ad(svc));
            let s = self.get_mut(svc);
            if want != s.muted {
                s.muted = want;
                fx.push(Effect::SetMuted(svc, want));
            }
        }
        fx
    }

    /// Which service a play/pause/next/previous goes to: the one named, else the owner, else the
    /// one on screen.
    pub fn target(&self, explicit: Option<Svc>) -> Svc {
        explicit.or(self.owner).unwrap_or(self.shown)
    }

    /// "play" or "pause" for a toggle aimed at `svc`.
    pub fn toggle_cmd(&self, svc: Svc) -> &'static str {
        if self.get(svc).playing { "pause" } else { "play" }
    }

    /// Position now, moved on from the last report while playing, capped at the duration.
    pub fn position_now(&self, svc: Svc, now_ms: u64) -> Option<f64> {
        let s = self.get(svc);
        let p = s.position?;
        let p = if s.playing { p + now_ms.saturating_sub(s.pos_at_ms) as f64 / 1000.0 } else { p };
        Some(match s.duration {
            Some(d) => p.min(d),
            None => p,
        })
    }

    /// What the bar, the media-controls entry, the tray and the mini player show.
    pub fn now_playing(&self, now_ms: u64) -> Option<NowPlaying> {
        let svc = self.owner?;
        let s = self.get(svc);
        Some(NowPlaying {
            svc,
            track: s.meta.clone(),
            playing: s.playing,
            position: self.position_now(svc, now_ms),
            duration: s.duration,
            can_next: s.actions.iter().any(|a| a == "nexttrack"),
            can_previous: s.actions.iter().any(|a| a == "previoustrack"),
            in_ad: self.in_ad(svc),
        })
    }

    /// The state the frame and mini player render, as JSON.
    pub fn to_json(&self, now_ms: u64) -> Value {
        let svc_json = |svc: Svc| {
            let s = self.get(svc);
            json!({
                "label": svc.label(),
                "loaded": s.loaded,
                "title": s.meta.as_ref().map(|t| t.title.as_str()),
                "artist": s.meta.as_ref().map(|t| t.artist.as_str()),
                "artwork": s.meta.as_ref().and_then(|t| t.artwork.as_deref()),
                "playing": s.playing,
                "position": self.position_now(svc, now_ms),
                "duration": s.duration,
                "muted": s.muted,
                "userMuted": s.user_muted,
                "inAd": self.in_ad(svc),
                "signedIn": s.signed_in,
            })
        };
        let np = self.now_playing(now_ms);
        json!({
            "shown": self.shown.key(),
            "owner": self.owner.map(Svc::key),
            "nowPlaying": np.map(|n| json!({
                "svc": n.svc.key(),
                "label": n.svc.label(),
                "title": n.track.as_ref().map(|t| t.title.as_str()),
                "artist": n.track.as_ref().map(|t| t.artist.as_str()),
                "artwork": n.track.as_ref().and_then(|t| t.artwork.clone()),
                "playing": n.playing,
                "position": n.position,
                "duration": n.duration,
                "canNext": n.can_next,
                "canPrevious": n.can_previous,
                "inAd": n.in_ad,
            })),
            "ytm": svc_json(Svc::Ytm),
            "spotify": svc_json(Svc::Spotify),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(title: &str, artist: &str) -> Option<Track> {
        Some(Track { title: title.into(), artist: artist.into(), album: String::new(), artwork: None })
    }

    fn play(p: &mut Player, svc: Svc, playing: bool) -> Vec<Effect> {
        p.page(svc, PageMsg::Playback { playing, t: Some(0.0), d: Some(200.0) }, 0)
    }

    #[test]
    fn starting_one_pauses_the_other() {
        let mut p = Player::new(Svc::Ytm, false);
        assert!(!play(&mut p, Svc::Ytm, true).contains(&Effect::Pause(Svc::Spotify)));
        assert_eq!(p.owner(), Some(Svc::Ytm));
        let fx = play(&mut p, Svc::Spotify, true);
        assert!(fx.contains(&Effect::Pause(Svc::Ytm)), "{fx:?}");
        assert_eq!(p.owner(), Some(Svc::Spotify));
    }

    #[test]
    fn owner_kept_while_paused_so_play_resumes_it() {
        let mut p = Player::new(Svc::Ytm, false);
        play(&mut p, Svc::Spotify, true);
        play(&mut p, Svc::Spotify, false);
        p.shown = Svc::Ytm;
        assert_eq!(p.owner(), Some(Svc::Spotify));
        assert_eq!(p.target(None), Svc::Spotify);
        assert_eq!(p.toggle_cmd(Svc::Spotify), "play");
        assert_eq!(p.target(Some(Svc::Ytm)), Svc::Ytm, "an explicit target wins");
    }

    #[test]
    fn nothing_played_yet_targets_the_shown_service() {
        let p = Player::new(Svc::Spotify, false);
        assert_eq!(p.target(None), Svc::Spotify);
        assert!(p.now_playing(0).is_none());
    }

    #[test]
    fn connect_mirroring_never_takes_the_bar() {
        // Spotify's hidden web player shows the desktop app's track, but nothing plays here.
        let mut p = Player::new(Svc::Ytm, false);
        p.page(Svc::Spotify, PageMsg::Meta(track("Remote song", "Someone")), 0);
        assert!(p.now_playing(0).is_none());
        assert_eq!(p.owner(), None);
    }

    #[test]
    fn repeated_playing_reports_do_not_pause_again() {
        let mut p = Player::new(Svc::Ytm, false);
        play(&mut p, Svc::Ytm, true);
        play(&mut p, Svc::Spotify, true); // pauses ytm (the page then reports paused)
        p.page(Svc::Ytm, PageMsg::Playback { playing: false, t: None, d: None }, 0);
        let fx = p.page(Svc::Spotify, PageMsg::Playback { playing: true, t: Some(5.0), d: None }, 5000);
        assert!(!fx.iter().any(|e| matches!(e, Effect::Pause(_))), "{fx:?}");
    }

    #[test]
    fn ad_mute_mutes_only_during_the_ad() {
        let mut p = Player::new(Svc::Spotify, true);
        play(&mut p, Svc::Spotify, true);
        let fx = p.page(Svc::Spotify, PageMsg::Meta(track("Advertisement", "")), 0);
        assert!(fx.contains(&Effect::SetMuted(Svc::Spotify, true)), "{fx:?}");
        assert!(!fx.iter().any(|e| matches!(e, Effect::SetMuted(Svc::Ytm, _))), "other service untouched");
        let fx = p.page(Svc::Spotify, PageMsg::Meta(track("NUMB", "XXXTENTACION")), 0);
        assert!(fx.contains(&Effect::SetMuted(Svc::Spotify, false)), "{fx:?}");
    }

    #[test]
    fn ad_mute_off_leaves_ads_audible() {
        let mut p = Player::new(Svc::Ytm, false);
        let fx = p.page(Svc::Ytm, PageMsg::AdHint(true), 0);
        assert!(!fx.iter().any(|e| matches!(e, Effect::SetMuted(..))));
        assert!(p.in_ad(Svc::Ytm));
        // Turning the setting on mid-ad mutes now; off again unmutes.
        assert!(p.set_ad_mute(true).contains(&Effect::SetMuted(Svc::Ytm, true)));
        assert!(p.set_ad_mute(false).contains(&Effect::SetMuted(Svc::Ytm, false)));
    }

    #[test]
    fn user_mute_survives_an_ad_ending() {
        let mut p = Player::new(Svc::Ytm, true);
        p.page(Svc::Ytm, PageMsg::AdHint(true), 0);
        assert!(p.get(Svc::Ytm).muted);
        p.toggle_user_mute(Svc::Ytm);
        let fx = p.page(Svc::Ytm, PageMsg::AdHint(false), 0);
        assert!(!fx.iter().any(|e| matches!(e, Effect::SetMuted(..))), "stays muted: {fx:?}");
        assert!(p.get(Svc::Ytm).muted);
        assert!(p.toggle_user_mute(Svc::Ytm).contains(&Effect::SetMuted(Svc::Ytm, false)));
    }

    #[test]
    fn user_mute_touches_one_service() {
        let mut p = Player::new(Svc::Ytm, false);
        let fx = p.toggle_user_mute(Svc::Spotify);
        assert_eq!(fx, vec![Effect::SetMuted(Svc::Spotify, true), Effect::Changed]);
        assert!(!p.get(Svc::Ytm).muted);
    }

    #[test]
    fn reload_clears_page_state_but_keeps_user_mute() {
        let mut p = Player::new(Svc::Ytm, false);
        play(&mut p, Svc::Ytm, true);
        p.page(Svc::Ytm, PageMsg::Meta(track("A", "B")), 0);
        p.toggle_user_mute(Svc::Ytm);
        p.page(Svc::Ytm, PageMsg::Ready, 0);
        let s = p.get(Svc::Ytm);
        assert!(s.loaded && !s.playing && s.meta.is_none());
        assert!(s.user_muted && s.muted);
    }

    #[test]
    fn position_moves_on_while_playing_and_caps_at_duration() {
        let mut p = Player::new(Svc::Ytm, false);
        p.page(Svc::Ytm, PageMsg::Playback { playing: true, t: Some(10.0), d: Some(12.0) }, 1_000);
        assert_eq!(p.position_now(Svc::Ytm, 2_500), Some(11.5));
        assert_eq!(p.position_now(Svc::Ytm, 60_000), Some(12.0));
        p.page(Svc::Ytm, PageMsg::Playback { playing: false, t: Some(11.0), d: None }, 3_000);
        assert_eq!(p.position_now(Svc::Ytm, 9_000), Some(11.0), "paused: frozen");
    }

    #[test]
    fn now_playing_reports_handlers_and_ads() {
        let mut p = Player::new(Svc::Ytm, false);
        p.page(Svc::Spotify, PageMsg::Actions(vec!["play".into(), "pause".into(), "nexttrack".into()]), 0);
        p.page(Svc::Spotify, PageMsg::Meta(track("Advertisement", "")), 0);
        play(&mut p, Svc::Spotify, true);
        let n = p.now_playing(0).unwrap();
        assert_eq!(n.svc, Svc::Spotify);
        assert!(n.can_next && !n.can_previous && n.in_ad && n.playing);
    }

    #[test]
    fn unchanged_messages_report_no_change() {
        let mut p = Player::new(Svc::Ytm, false);
        assert!(p.page(Svc::Ytm, PageMsg::AdHint(false), 0).is_empty());
        assert_eq!(p.page(Svc::Ytm, PageMsg::AdHint(true), 0), vec![Effect::Changed]);
        assert!(p.page(Svc::Ytm, PageMsg::AdHint(true), 0).is_empty());
    }

    #[test]
    fn json_shape_for_the_frame() {
        let mut p = Player::new(Svc::Spotify, false);
        p.page(Svc::Ytm, PageMsg::Meta(track("Song", "Band")), 0);
        play(&mut p, Svc::Ytm, true);
        let j = p.to_json(0);
        assert_eq!(j["shown"], "spotify");
        assert_eq!(j["owner"], "ytm");
        assert_eq!(j["nowPlaying"]["title"], "Song");
        assert_eq!(j["nowPlaying"]["label"], "YouTube Music");
        assert_eq!(j["ytm"]["playing"], true);
        assert_eq!(j["spotify"]["playing"], false);
    }
}
