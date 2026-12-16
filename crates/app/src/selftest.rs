//! `--selftest <report.json>`: drives the real app against the built-in fixture pages and checks
//! what the user would see and hear: who owns the bar, pausing the other service, media keys,
//! mute, ad-mute, the theme switch, the tray menu, the mini player, hiding to the tray, the
//! settings file and the view layout. Writes a JSON report and exits 0 only if every check passed.

use crate::{
    UserEvent,
    app::App,
    log::log,
    tray::TrayAction,
    views, winutil,
};
use duetport_core::{Svc, layout::main_layout, protocol::FrameCmd, settings::Settings};
use serde_json::json;
use std::{collections::HashMap, path::PathBuf, time::Instant};
use tao::{event_loop::EventLoopWindowTarget, platform::windows::WindowExtWindows};

type Ev<'a> = &'a EventLoopWindowTarget<UserEvent>;

#[derive(Default)]
pub struct Ctx {
    scripts: HashMap<String, String>,
    stash: HashMap<&'static str, String>,
}

struct Step {
    name: &'static str,
    timeout_ms: u64,
    action: fn(&mut App, Ev, &mut Ctx),
    /// Ok when the step passed; Err with what was seen instead. Gets the ms since the action.
    check: fn(&App, &Ctx, u64) -> Result<(), String>,
}

fn title(app: &App, s: Svc) -> String {
    app.player.get(s).meta.as_ref().map(|t| t.title.clone()).unwrap_or_default()
}

fn muted(app: &App, s: Svc) -> bool {
    views::is_muted(app.view(s)).unwrap_or(false)
}

fn eval_into(view: &wry::WebView, app: &App, key: &str, js: &str) {
    let p = app.proxy.clone();
    let key = key.to_string();
    let _ = view.evaluate_script_with_callback(js, move |v| {
        let _ = p.send_event(UserEvent::Script { key: key.clone(), value: v });
    });
}

fn fixture_ad(app: &App, s: Svc, secs: u32) {
    let _ = app.view(s).evaluate_script(&format!("window.__fixture && window.__fixture.ad({secs})"));
}

fn nothing(_: &mut App, _: Ev, _: &mut Ctx) {}

/// What the bar (or mini player) shows: title, whether the pause icon is the visible one,
/// and whether the artwork image actually loaded.
const BAR_PROBE: &str = "(function(){var g=function(i){return document.getElementById(i)};\
return [g('title').textContent, !g('ico-pause').hasAttribute('hidden') && g('ico-play').hasAttribute('hidden'), \
!g('art').hidden && g('art').complete && g('art').naturalWidth > 0];})()";

fn bar_want(title: &str) -> String {
    serde_json::to_string(&json!([title, true, true])).unwrap()
}

fn ok_if(cond: bool, seen: impl FnOnce() -> String) -> Result<(), String> {
    if cond { Ok(()) } else { Err(seen()) }
}

fn steps() -> Vec<Step> {
    vec![
        Step {
            name: "frame and both service pages load",
            timeout_ms: 30_000,
            action: nothing,
            check: |a, _, _| {
                ok_if(a.frame_ready && a.player.get(Svc::Ytm).loaded && a.player.get(Svc::Spotify).loaded, || {
                    format!("frame={} ytm={} spotify={}", a.frame_ready, a.player.get(Svc::Ytm).loaded, a.player.get(Svc::Spotify).loaded)
                })
            },
        },
        Step {
            name: "theme applied to both pages",
            timeout_ms: 8_000,
            action: nothing,
            check: |a, _, _| ok_if(a.player.get(Svc::Ytm).theme_applied && a.player.get(Svc::Spotify).theme_applied, || "theme not reported".into()),
        },
        Step {
            name: "signed-in state read from both pages",
            timeout_ms: 8_000,
            action: nothing,
            check: |a, _, _| {
                ok_if(a.player.get(Svc::Ytm).signed_in == Some(true) && a.player.get(Svc::Spotify).signed_in == Some(true), || {
                    format!("ytm={:?} spotify={:?}", a.player.get(Svc::Ytm).signed_in, a.player.get(Svc::Spotify).signed_in)
                })
            },
        },
        Step {
            name: "play YouTube Music: it owns the bar",
            timeout_ms: 8_000,
            action: |a, _, _| a.page_cmd(Svc::Ytm, "play", None),
            check: |a, _, _| {
                let s = a.player.get(Svc::Ytm);
                ok_if(s.playing && title(a, Svc::Ytm) == "Fixture One" && a.player.owner() == Some(Svc::Ytm), || {
                    format!("playing={} title={:?} owner={:?}", s.playing, title(a, Svc::Ytm), a.player.owner())
                })
            },
        },
        Step {
            name: "media-controls entry shows the track",
            timeout_ms: 5_000,
            action: nothing,
            check: |a, _, _| {
                let snap = a.smtc.as_ref().map(|s| s.snapshot());
                ok_if(snap == Some(("playing".into(), "Fixture One".into())), || format!("{snap:?}"))
            },
        },
        Step {
            name: "starting Spotify pauses YouTube Music",
            timeout_ms: 8_000,
            action: |a, _, _| a.page_cmd(Svc::Spotify, "play", None),
            check: |a, _, _| {
                ok_if(a.player.get(Svc::Spotify).playing && !a.player.get(Svc::Ytm).playing && a.player.owner() == Some(Svc::Spotify), || {
                    format!("spotify={} ytm={} owner={:?}", a.player.get(Svc::Spotify).playing, a.player.get(Svc::Ytm).playing, a.player.owner())
                })
            },
        },
        Step {
            name: "media key pause goes to the playing service",
            timeout_ms: 5_000,
            action: |a, _, _| a.on_smtc("pause"),
            check: |a, _, _| ok_if(!a.player.get(Svc::Spotify).playing && !a.player.get(Svc::Ytm).playing, || "still playing".into()),
        },
        Step {
            name: "media key play resumes it",
            timeout_ms: 5_000,
            action: |a, _, _| a.on_smtc("play"),
            check: |a, _, _| ok_if(a.player.get(Svc::Spotify).playing && !a.player.get(Svc::Ytm).playing, || "not resumed".into()),
        },
        Step {
            name: "media key next",
            timeout_ms: 5_000,
            action: |a, _, _| a.on_smtc("next"),
            check: |a, _, _| ok_if(title(a, Svc::Spotify) == "Fixture Two" && a.player.get(Svc::Spotify).playing, || title(a, Svc::Spotify)),
        },
        Step {
            name: "media key previous",
            timeout_ms: 5_000,
            action: |a, _, _| a.on_smtc("previous"),
            check: |a, _, _| ok_if(title(a, Svc::Spotify) == "Fixture One", || title(a, Svc::Spotify)),
        },
        Step {
            name: "mute one service, the other is untouched",
            timeout_ms: 3_000,
            action: |a, t, _| a.handle(FrameCmd::Mute(Svc::Spotify), false, t),
            check: |a, _, _| ok_if(muted(a, Svc::Spotify) && !muted(a, Svc::Ytm), || format!("spotify={} ytm={}", muted(a, Svc::Spotify), muted(a, Svc::Ytm))),
        },
        Step {
            name: "unmute",
            timeout_ms: 3_000,
            action: |a, t, _| a.handle(FrameCmd::Mute(Svc::Spotify), false, t),
            check: |a, _, _| ok_if(!muted(a, Svc::Spotify), || "still muted".into()),
        },
        Step {
            name: "with ad-mute off, a Spotify ad plays out loud",
            timeout_ms: 5_000,
            action: |a, _, _| fixture_ad(a, Svc::Spotify, 3),
            check: |a, _, _| {
                ok_if(a.player.in_ad(Svc::Spotify) && !muted(a, Svc::Spotify) && a.player.get(Svc::Spotify).playing, || {
                    format!("in_ad={} muted={}", a.player.in_ad(Svc::Spotify), muted(a, Svc::Spotify))
                })
            },
        },
        Step {
            name: "after the ad the song resumes",
            timeout_ms: 8_000,
            action: nothing,
            check: |a, _, _| {
                ok_if(!a.player.in_ad(Svc::Spotify) && title(a, Svc::Spotify) == "Fixture One" && a.player.get(Svc::Spotify).playing, || {
                    format!("in_ad={} title={:?}", a.player.in_ad(Svc::Spotify), title(a, Svc::Spotify))
                })
            },
        },
        Step {
            name: "ad-mute on: a Spotify ad is muted, YouTube Music untouched",
            timeout_ms: 5_000,
            action: |a, _, _| {
                a.set_setting("adMute", true);
                fixture_ad(a, Svc::Spotify, 3);
            },
            check: |a, _, _| {
                ok_if(a.player.in_ad(Svc::Spotify) && muted(a, Svc::Spotify) && !muted(a, Svc::Ytm) && a.player.get(Svc::Spotify).playing, || {
                    format!("in_ad={} muted={} ytm_muted={}", a.player.in_ad(Svc::Spotify), muted(a, Svc::Spotify), muted(a, Svc::Ytm))
                })
            },
        },
        Step {
            name: "ad-mute: unmuted when the ad ends",
            timeout_ms: 8_000,
            action: nothing,
            check: |a, _, _| ok_if(!a.player.in_ad(Svc::Spotify) && !muted(a, Svc::Spotify), || format!("in_ad={} muted={}", a.player.in_ad(Svc::Spotify), muted(a, Svc::Spotify))),
        },
        Step {
            name: "ad-mute: a YouTube Music ad (page hint) is muted",
            timeout_ms: 8_000,
            action: |a, _, _| {
                a.page_cmd(Svc::Ytm, "play", None);
                fixture_ad(a, Svc::Ytm, 3);
            },
            check: |a, _, _| {
                ok_if(a.player.in_ad(Svc::Ytm) && muted(a, Svc::Ytm) && !a.player.get(Svc::Spotify).playing, || {
                    format!("in_ad={} muted={} spotify_playing={}", a.player.in_ad(Svc::Ytm), muted(a, Svc::Ytm), a.player.get(Svc::Spotify).playing)
                })
            },
        },
        Step {
            name: "ad-mute: YouTube Music unmuted after its ad",
            timeout_ms: 8_000,
            action: nothing,
            check: |a, _, _| ok_if(!a.player.in_ad(Svc::Ytm) && !muted(a, Svc::Ytm) && a.player.get(Svc::Ytm).playing, || format!("in_ad={} muted={}", a.player.in_ad(Svc::Ytm), muted(a, Svc::Ytm))),
        },
        Step {
            name: "theme switch off removes the restyle",
            timeout_ms: 5_000,
            action: |a, _, _| a.set_setting("theme", false),
            check: |a, _, _| ok_if(!a.player.get(Svc::Ytm).theme_applied && !a.player.get(Svc::Spotify).theme_applied, || "still applied".into()),
        },
        Step {
            name: "theme switch on brings it back",
            timeout_ms: 5_000,
            action: |a, _, _| a.set_setting("theme", true),
            check: |a, _, _| ok_if(a.player.get(Svc::Ytm).theme_applied && a.player.get(Svc::Spotify).theme_applied, || "not applied".into()),
        },
        Step {
            name: "tray icon present; tray Pause pauses",
            timeout_ms: 5_000,
            action: |a, t, _| {
                if let Some(id) = a.tray.as_ref().and_then(|tr| tr.id_of(TrayAction::Toggle)) {
                    let act = a.tray.as_ref().and_then(|tr| tr.action(&id)).unwrap();
                    a.on_tray(act, t);
                }
            },
            check: |a, _, _| ok_if(a.tray.is_some() && !a.player.get(Svc::Ytm).playing, || format!("tray={} playing={}", a.tray.is_some(), a.player.get(Svc::Ytm).playing)),
        },
        Step {
            name: "tray Play resumes",
            timeout_ms: 5_000,
            action: |a, t, _| a.on_tray(TrayAction::Toggle, t),
            check: |a, _, _| ok_if(a.player.get(Svc::Ytm).playing, || "not playing".into()),
        },
        Step {
            name: "tray Next",
            timeout_ms: 5_000,
            action: |a, t, c| {
                c.stash.insert("before", title(a, Svc::Ytm));
                a.on_tray(TrayAction::Next, t);
            },
            check: |a, c, _| {
                let before = c.stash.get("before").cloned().unwrap_or_default();
                ok_if(!title(a, Svc::Ytm).is_empty() && title(a, Svc::Ytm) != before, || format!("{before:?} -> {:?}", title(a, Svc::Ytm)))
            },
        },
        Step {
            name: "frame bar shows the playing track, its artwork and a pause button",
            timeout_ms: 5_000,
            action: |a, _, _| eval_into(&a.frame, a, "frameBar", BAR_PROBE),
            check: |a, c, ms| {
                let want = bar_want(&title(a, Svc::Ytm));
                let got = c.scripts.get("frameBar").cloned().unwrap_or_default();
                if got != want && ms % 1000 < 200 {
                    eval_into(&a.frame, a, "frameBar", BAR_PROBE);
                }
                ok_if(got == want, || format!("{got} want {want}"))
            },
        },
        Step {
            name: "mini player opens on top",
            timeout_ms: 8_000,
            action: |a, t, _| a.handle(FrameCmd::Mini(true), false, t),
            check: |a, _, _| {
                let m = a.mini.as_ref();
                let vis = m.is_some_and(|m| winutil::is_visible(m.window.hwnd()));
                let top = m.is_some_and(|m| winutil::is_topmost(m.window.hwnd()));
                ok_if(m.is_some_and(|m| m.ready) && vis && top, || format!("open={} ready={} visible={vis} topmost={top}", m.is_some(), m.is_some_and(|m| m.ready)))
            },
        },
        Step {
            name: "mini player shows the playing track, its artwork and a pause button",
            timeout_ms: 5_000,
            action: |a, _, _| {
                if let Some(m) = &a.mini {
                    eval_into(&m.view, a, "miniBar", BAR_PROBE);
                }
            },
            check: |a, c, ms| {
                let want = bar_want(&title(a, Svc::Ytm));
                let got = c.scripts.get("miniBar").cloned().unwrap_or_default();
                if got != want
                    && ms % 1000 < 200
                    && let Some(m) = &a.mini
                {
                    eval_into(&m.view, a, "miniBar", BAR_PROBE);
                }
                ok_if(got == want, || format!("{got} want {want}"))
            },
        },
        Step {
            name: "mini player closes",
            timeout_ms: 3_000,
            action: |a, t, _| a.handle(FrameCmd::Mini(false), false, t),
            check: |a, _, _| ok_if(a.mini.is_none(), || "still open".into()),
        },
        Step {
            name: "hidden to tray for 3 s: still playing",
            timeout_ms: 8_000,
            action: |a, _, _| a.hide_to_tray(),
            check: |a, _, ms| {
                ok_if(ms >= 3_000 && !winutil::is_visible(a.window.hwnd()) && a.player.get(Svc::Ytm).playing, || {
                    format!("visible={} playing={}", winutil::is_visible(a.window.hwnd()), a.player.get(Svc::Ytm).playing)
                })
            },
        },
        Step {
            name: "shown again from the tray",
            timeout_ms: 3_000,
            action: |a, _, _| a.show_main(),
            check: |a, _, _| ok_if(winutil::is_visible(a.window.hwnd()), || "not visible".into()),
        },
        Step {
            name: "settings panel hides the service views",
            timeout_ms: 3_000,
            action: |a, t, _| a.handle(FrameCmd::SettingsPanel(true), false, t),
            check: |a, _, _| {
                let v = Svc::ALL.map(|s| views::is_visible(a.view(s)));
                ok_if(v == [Some(false), Some(false)], || format!("{v:?}"))
            },
        },
        Step {
            name: "closing settings shows the chosen service again",
            timeout_ms: 3_000,
            action: |a, t, _| {
                a.handle(FrameCmd::SettingsPanel(false), false, t);
                a.handle(FrameCmd::Show(Svc::Spotify), false, t);
            },
            check: |a, _, _| {
                let v = Svc::ALL.map(|s| views::is_visible(a.view(s)));
                ok_if(v == [Some(false), Some(true)], || format!("{v:?}"))
            },
        },
        Step {
            name: "settings saved to disk",
            timeout_ms: 3_000,
            action: nothing,
            check: |a, _, _| {
                let (s, _) = Settings::load(&a.settings_path);
                ok_if(s.ad_mute && s.theme && s.last_service == "spotify", || format!("{s:?}"))
            },
        },
        Step {
            name: "service view fills the content area",
            timeout_ms: 3_000,
            action: nothing,
            check: |a, _, _| {
                let size = a.window.inner_size();
                let want = views::rect(main_layout(size.width, size.height, a.window.scale_factor()).content);
                let got = a.view(Svc::Spotify).bounds().ok();
                ok_if(got.as_ref().is_some_and(|g| g.position == want.position && g.size == want.size), || format!("{got:?} want {want:?}"))
            },
        },
    ]
}

pub struct SelfTest {
    report: PathBuf,
    data: PathBuf,
    steps: Vec<Step>,
    idx: usize,
    started: Option<Instant>,
    total: Instant,
    ctx: Ctx,
    results: Vec<serde_json::Value>,
}

impl SelfTest {
    pub fn new(report: PathBuf, data: PathBuf) -> SelfTest {
        SelfTest { report, data, steps: steps(), idx: 0, started: None, total: Instant::now(), ctx: Ctx::default(), results: Vec::new() }
    }

    pub fn script_result(&mut self, key: String, value: String) {
        self.ctx.scripts.insert(key, value);
    }

    /// Runs one step forward. Returns the exit code when finished.
    pub fn tick(&mut self, app: &mut App, target: Ev) -> Option<i32> {
        let step = self.steps.get(self.idx)?;
        let started = match self.started {
            Some(s) => s,
            None => {
                (step.action)(app, target, &mut self.ctx);
                let now = Instant::now();
                self.started = Some(now);
                now
            }
        };
        let ms = started.elapsed().as_millis() as u64;
        let res = (step.check)(app, &self.ctx, ms);
        let done = res.is_ok() || ms >= step.timeout_ms;
        if !done {
            return None;
        }
        let ok = res.is_ok();
        log(format!("selftest {} {} ({ms} ms){}", if ok { "PASS" } else { "FAIL" }, step.name, res.as_ref().err().map(|e| format!(": {e}")).unwrap_or_default()));
        self.results.push(json!({ "check": step.name, "pass": ok, "ms": ms, "seen": res.err() }));
        self.idx += 1;
        self.started = None;
        if self.idx < self.steps.len() {
            return None;
        }
        let passed = self.results.iter().filter(|r| r["pass"] == true).count();
        let failed = self.results.len() - passed;
        let report = json!({
            "app": "duetport",
            "version": crate::app::VERSION,
            "webview2": wry::webview_version().ok(),
            "passed": passed,
            "failed": failed,
            "seconds": self.total.elapsed().as_secs_f64(),
            "profile": self.data.to_string_lossy(),
            "checks": self.results,
        });
        let _ = std::fs::write(&self.report, serde_json::to_vec_pretty(&report).unwrap());
        log(format!("selftest done: {passed} passed, {failed} failed"));
        Some(if failed == 0 { 0 } else { 1 })
    }
}
