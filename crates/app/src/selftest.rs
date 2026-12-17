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
use duetport_core::{
    Svc,
    layout::main_layout,
    protocol::FrameCmd,
    search::{Hit, Kind, Status},
    settings::Settings,
};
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

/// The settled results of the latest query (empty while that service is still on it).
fn hits(app: &App, s: Svc) -> Vec<Hit> {
    let settled = app.search.status(s) == &Status::Done && app.search.hits_query(s) == app.search.query();
    if settled { app.search.hits(s).to_vec() } else { Vec::new() }
}

/// Status, query and result count per service, for failure messages.
fn sides(app: &App) -> String {
    Svc::ALL.map(|s| format!("{}={:?} for {:?}: {}", s.key(), app.search.status(s), app.search.hits_query(s), app.search.hits(s).len())).join(", ")
}

/// The latest query settled with no results in this service.
fn settled_empty(app: &App, s: Svc) -> bool {
    app.search.status(s) == &Status::Done && app.search.hits_query(s) == app.search.query() && app.search.hits(s).is_empty()
}

fn kinds(app: &App, s: Svc) -> Vec<&'static str> {
    hits(app, s).iter().map(|h| h.kind.key()).collect()
}

fn visible(app: &App) -> [Option<bool>; 2] {
    Svc::ALL.map(|s| views::is_visible(app.view(s)))
}

/// Opens the first result of `kind` from the current search; stashes its title as "want".
fn pick_first(app: &mut App, t: Ev, c: &mut Ctx, svc: Svc, kind: Kind, skip: usize) {
    let id = app.search.hits_id(svc);
    if let Some(h) = hits(app, svc).into_iter().filter(|h| h.kind == kind).nth(skip) {
        c.stash.insert("want", h.title.clone());
        app.handle(FrameCmd::Pick { svc, id, idx: h.idx }, false, t);
    }
}

/// Counts of result buttons the frame shows: [YouTube Music, Spotify].
const HITS_PROBE: &str = "[document.querySelectorAll('.col[data-svc=ytm] .hit').length, document.querySelectorAll('.col[data-svc=spotify] .hit').length]";
/// Titles of the results the frame marks explicit, per service.
const EXPLICIT_PROBE: &str = "['ytm','spotify'].map(function(s){return Array.prototype.map.call(document.querySelectorAll('.col[data-svc='+s+'] .hit'), function(b){return b.querySelector('.e') ? b.querySelector('.t').textContent : null}).filter(Boolean)})";
/// Types into the frame's search box the way a person does (no Enter).
fn type_query(app: &App, q: &str) {
    let js = format!("(function(){{var q=document.getElementById('q');q.focus();q.value={};q.dispatchEvent(new Event('input',{{bubbles:true}}))}})()", serde_json::to_string(q).unwrap());
    let _ = app.frame.evaluate_script(&js);
}
/// The YouTube Music stand-in's page and search count; both reset if the page reloads.
const YTM_PAGE_PROBE: &str = "[window.__fixture.state().page, window.__fixture.state().searches]";

/// Re-runs a probe about once a second until it gives `want`.
fn probe_until(view: &wry::WebView, a: &App, c: &Ctx, ms: u64, key: &str, js: &str, want: &str) -> Result<(), String> {
    let got = c.scripts.get(key).cloned().unwrap_or_default();
    if got != want && ms % 1000 < 200 {
        eval_into(view, a, key, js);
    }
    ok_if(got == want, || format!("{got} want {want}"))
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
            name: "search panel hides the service views",
            timeout_ms: 3_000,
            action: |a, t, _| a.handle(FrameCmd::SearchPanel(true), false, t),
            check: |a, _, _| ok_if(a.search.open && visible(a) == [Some(false), Some(false)], || format!("open={} {:?}", a.search.open, visible(a))),
        },
        Step {
            name: "search both: each service lists its own results, in its own order",
            timeout_ms: 10_000,
            action: |a, t, _| a.handle(FrameCmd::Search("fixture".into()), false, t),
            check: |a, _, _| {
                let (y, s) = (kinds(a, Svc::Ytm), kinds(a, Svc::Spotify));
                let titled = Svc::ALL.into_iter().all(|sv| hits(a, sv).iter().all(|h| h.title.starts_with("fixture ")));
                ok_if(y == ["song", "song", "video", "album", "artist"] && s == ["song", "song", "song", "album"] && titled, || {
                    sides(a)
                })
            },
        },
        Step {
            name: "frame shows both result lists",
            timeout_ms: 5_000,
            action: |a, _, _| eval_into(&a.frame, a, "hits", HITS_PROBE),
            check: |a, c, ms| probe_until(&a.frame, a, c, ms, "hits", HITS_PROBE, "[5,4]"),
        },
        Step {
            name: "the first results show before the list has settled",
            timeout_ms: 1_000,
            action: nothing,
            check: |a, _, _| {
                let (first, done) = (a.search.took_ms(Svc::Spotify), a.search.done_ms(Svc::Spotify));
                ok_if(matches!((first, done), (Some(f), Some(d)) if f + 300 <= d), || format!("first={first:?} settled={done:?}"))
            },
        },
        Step {
            name: "explicit songs carry the E badge, the others do not",
            timeout_ms: 3_000,
            action: |a, _, _| eval_into(&a.frame, a, "explicit", EXPLICIT_PROBE),
            check: |a, c, ms| {
                let marked = |s| hits(a, s).iter().filter(|h| h.explicit).map(|h| h.title.clone()).collect::<Vec<_>>();
                let want = vec!["fixture song one".to_string()];
                ok_if(marked(Svc::Ytm) == want && marked(Svc::Spotify) == want, || format!("ytm={:?} spotify={:?}", marked(Svc::Ytm), marked(Svc::Spotify)))?;
                probe_until(&a.frame, a, c, ms, "explicit", EXPLICIT_PROBE, r#"[["fixture song one"],["fixture song one"]]"#)
            },
        },
        Step {
            name: "typing searches without Enter; no results says so in both",
            timeout_ms: 10_000,
            action: |a, _, _| type_query(a, "nothing"),
            check: |a, _, _| {
                let empty = Svc::ALL.map(|s| settled_empty(a, s));
                ok_if(a.search.query() == "nothing" && empty == [true, true], || format!("query={:?} {}", a.search.query(), sides(a)))
            },
        },
        Step {
            name: "Spotify's signed-out layout is read too",
            timeout_ms: 10_000,
            action: |a, t, _| a.handle(FrameCmd::Search("classic fixture".into()), false, t),
            check: |a, _, _| {
                let s = kinds(a, Svc::Spotify);
                let titled = hits(a, Svc::Spotify).iter().all(|h| h.title.starts_with("classic fixture "));
                ok_if(s == ["song", "song", "song", "album"] && titled, || sides(a))
            },
        },
        Step {
            name: "typing on while a search runs: each service then searches the latest text",
            timeout_ms: 10_000,
            action: |a, t, _| {
                a.handle(FrameCmd::Search("fixt".into()), false, t);
                a.handle(FrameCmd::Search("fixtu".into()), false, t);
                a.handle(FrameCmd::Search("fixture".into()), false, t);
            },
            check: |a, _, _| ok_if(hits(a, Svc::Ytm).len() == 5 && hits(a, Svc::Spotify).len() == 4, || format!("{} and {}", hits(a, Svc::Ytm).len(), hits(a, Svc::Spotify).len())),
        },
        Step {
            name: "picking a Spotify song plays it there, pauses YouTube Music, closes search",
            timeout_ms: 8_000,
            action: |a, t, c| pick_first(a, t, c, Svc::Spotify, Kind::Song, 1),
            check: |a, c, _| {
                let want = c.stash.get("want").cloned().unwrap_or_default();
                let sp = a.player.get(Svc::Spotify);
                ok_if(
                    !want.is_empty() && sp.playing && title(a, Svc::Spotify) == want && !a.player.get(Svc::Ytm).playing && !a.search.open && visible(a) == [Some(false), Some(true)],
                    || format!("want={want:?} title={:?} playing={} ytm_playing={} open={} {:?}", title(a, Svc::Spotify), sp.playing, a.player.get(Svc::Ytm).playing, a.search.open, visible(a)),
                )
            },
        },
        Step {
            name: "picking a YouTube Music album opens its page in place, no reload",
            timeout_ms: 6_000,
            action: |a, t, c| {
                a.handle(FrameCmd::SearchPanel(true), false, t);
                pick_first(a, t, c, Svc::Ytm, Kind::Album, 0);
                eval_into(a.view(Svc::Ytm), a, "ytmPage", YTM_PAGE_PROBE);
            },
            check: |a, c, ms| {
                probe_until(a.view(Svc::Ytm), a, c, ms, "ytmPage", YTM_PAGE_PROBE, r#"["album",5]"#)?;
                ok_if(!a.search.open && visible(a) == [Some(true), Some(false)], || format!("open={} {:?}", a.search.open, visible(a)))
            },
        },
        Step {
            name: "Ctrl+K inside a service page opens search",
            timeout_ms: 3_000,
            action: |a, _, _| {
                let _ = a.view(Svc::Ytm).evaluate_script("window.dispatchEvent(new KeyboardEvent('keydown', { key: 'k', ctrlKey: true, bubbles: true }))");
            },
            check: |a, _, _| ok_if(a.search.open && visible(a) == [Some(false), Some(false)], || format!("open={} {:?}", a.search.open, visible(a))),
        },
        Step {
            name: "closing search shows the service again",
            timeout_ms: 3_000,
            action: |a, t, _| a.handle(FrameCmd::SearchPanel(false), false, t),
            check: |a, _, _| ok_if(!a.search.open && visible(a) == [Some(true), Some(false)], || format!("open={} {:?}", a.search.open, visible(a))),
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
