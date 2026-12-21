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
    layout::{main_layout, with_queue},
    likes::{self, Status as LikeStatus},
    lyrics::Status as LyStatus,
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

/// The view of a service the checks need: it is on in the self-test unless a check says otherwise.
fn view_of(app: &App, s: Svc) -> &wry::WebView {
    app.view(s).expect("the service is on")
}

fn title(app: &App, s: Svc) -> String {
    app.player.get(s).meta.as_ref().map(|t| t.title.clone()).unwrap_or_default()
}

fn muted(app: &App, s: Svc) -> bool {
    views::is_muted(view_of(app, s)).unwrap_or(false)
}

fn eval_into(view: &wry::WebView, app: &App, key: &str, js: &str) {
    let p = app.proxy.clone();
    let key = key.to_string();
    let _ = view.evaluate_script_with_callback(js, move |v| {
        let _ = p.send_event(UserEvent::Script { key: key.clone(), value: v });
    });
}

fn fixture_ad(app: &App, s: Svc, secs: u32) {
    let _ = view_of(app, s).evaluate_script(&format!("window.__fixture && window.__fixture.ad({secs})"));
}

/// An ad whose own Skip button shows after 1.5 s (YouTube Music's kind).
fn fixture_skippable_ad(app: &App, s: Svc, secs: u32) {
    let _ = view_of(app, s).evaluate_script(&format!("window.__fixture && window.__fixture.ad({secs}, true)"));
}

/// A skippable ad whose Skip button ignores scripted presses (what YouTube's own button did).
fn fixture_strict_ad(app: &App, s: Svc, secs: u32) {
    let _ = view_of(app, s).evaluate_script(&format!("window.__fixture && window.__fixture.ad({secs}, 'strict')"));
}

/// The pick from a service's home with this title: (read id, idx).
fn pick_of(app: &App, s: Svc, title: &str) -> Option<(u32, u32)> {
    let (v, items) = app.picks[s.idx()].as_ref()?;
    items.iter().find(|p| p.title == title).map(|p| (*v, p.idx))
}

fn pick_titles(app: &App, s: Svc) -> Vec<String> {
    app.picks[s.idx()].as_ref().map(|(_, items)| items.iter().map(|p| p.title.clone()).collect()).unwrap_or_default()
}

/// Is Home's own panel open with both service views hidden?
fn on_home(app: &App) -> bool {
    app.search.open && visible(app) == HIDDEN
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

/// Is the service's view exactly the content area?
fn fills_content(a: &App, s: Svc) -> Result<(), String> {
    let size = a.window.inner_size();
    let want = views::rect(main_layout(size.width, size.height, a.window.scale_factor()).content);
    let got = view_of(a, s).bounds().ok();
    ok_if(got.as_ref().is_some_and(|g| g.position == want.position && g.size == want.size), || format!("{got:?} want {want:?}"))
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

/// No service page on screen; just this one.
const HIDDEN: [Option<bool>; Svc::COUNT] = [Some(false); Svc::COUNT];
fn only(svc: Svc) -> [Option<bool>; Svc::COUNT] {
    Svc::ALL.map(|s| Some(s == svc))
}

fn visible(app: &App) -> [Option<bool>; Svc::COUNT] {
    Svc::ALL.map(|s| views::is_visible(view_of(app, s)))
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
/// Home is up with its decks, and the picks tiles per service.
const HOME_PROBE: &str = "[!document.getElementById('home').hidden, document.querySelectorAll('.deck:not([hidden])').length, \
document.querySelectorAll('.picks[data-picks=ytm] .tile').length, document.querySelectorAll('.picks[data-picks=spotify] .tile').length]";
/// Each deck's title and whether it shows as playing.
const DECKS_PROBE: &str = "Array.prototype.slice.call(document.querySelectorAll('.deck'),0,2).map( function(d){return [d.querySelector('.deck-title').textContent, d.classList.contains('playing')]})";
/// The dock's Skip ad button is showing.
const SKIP_PROBE: &str = "!document.getElementById('skip-ad').hidden";
/// How many boxes on Home scroll (should be one: the page itself), with results showing.
const SCROLL_PROBE: &str = "[Array.prototype.filter.call(document.querySelectorAll('#home, #home *'), function(e){var o=getComputedStyle(e).overflowY;return o==='auto'||o==='scroll'}).length, !document.getElementById('results').hidden]";
/// The player dock's zone height in CSS pixels.
const DOCK_PROBE: &str = "Math.round(document.getElementById('bar').getBoundingClientRect().height)";
/// Jump back in rows, and each service's share of listening time as shown.
const RECENT_PROBE: &str = "[document.querySelectorAll('#recent .chip').length, document.getElementById('st-ytm').textContent !== '0%', document.getElementById('st-spotify').textContent !== '0%']";
/// The stand-in's audio after the site sets 50%: [site %, played per mille, our level %].
const VOLUME_PROBE: &str = "(function(){var a=document.querySelector('#player audio');a.volume=0.5;var s=window.__duetport.sound(a);return [Math.round(s.site*100),Math.round(s.played*1000),Math.round(s.level*100)]})()";
/// The stand-in's audio with our boost: [played per mille, level %, boost gains, limiter on, routed, playing].
const BOOST_PROBE: &str = "(function(){var a=document.querySelector('#player audio'),s=window.__duetport.sound(a);return [Math.round(s.played*1000),Math.round(s.level*100),s.boost.join(),s.limited,s.routed,!a.paused]})()";
/// Our boost's audio context and the stand-in's audio: [context state, playing].
const BOOST_CTX_PROBE: &str = "(function(){var a=document.querySelector('#player audio');return [window.__duetport.sound(a).ctx,!a.paused]})()";
/// The dock's volume sliders.
const VOLUME_UI_PROBE: &str = "['ytm','spotify'].map(function(k){return document.querySelector('.vol[data-svc='+k+'] input').value})";
/// The stand-in's audio position, in seconds.
const MOVING_PROBE: &str = "document.querySelector('audio').currentTime";
/// The playing stand-in's position, in whole seconds.
const SEEK_PROBE: &str = "Math.round(document.querySelector('audio').currentTime)";
/// Whether the dock's position bar is disabled.
const SEEK_UI_PROBE: &str = "document.getElementById('seek').disabled";
/// [dock inside the window, rail labels hidden].
const SHORT_PROBE: &str = "(function(){var b=document.getElementById('bar').getBoundingClientRect();return [Math.round(b.bottom)<=innerHeight,getComputedStyle(document.querySelector('#side .name')).display==='none']})()";
/// ArrowRight on "This week": [focused range, its aria-checked, its tabIndex, This week's tabIndex].
const RADIO_PROBE: &str = "(function(){var q=document.getElementById('q');q.value='';q.dispatchEvent(new Event('input',{bubbles:true}));var w=document.querySelector('.seg [data-range=week]');w.click();w.focus();w.dispatchEvent(new KeyboardEvent('keydown',{key:'ArrowRight',bubbles:true}));var f=document.activeElement;var r=[f.dataset.range,f.getAttribute('aria-checked'),f.tabIndex,w.tabIndex];w.click();return r})()";
/// [the main area's message, whether its Try again button is hidden].
const FAILED_PROBE: &str = "[document.getElementById('placeholder-text').textContent,document.getElementById('retry').hidden]";
/// The Spotify stand-in's page.
const SPOTIFY_PAGE_PROBE: &str = "window.__fixture.state().page";
/// [hearts showing, YouTube Music's heart filled, Spotify's heart filled].
const HEARTS_PROBE: &str = "(function(){var h=document.getElementById('hearts');return [!h.hidden].concat(['ytm','spotify'].map(function(k){return document.querySelector('.heart[data-svc='+k+']').classList.contains('liked')}))})()";
/// [like list showing, its rows, the dimmed backdrop showing].
const LIKE_LIST_PROBE: &str = "[!document.getElementById('like-pick').hidden, document.querySelectorAll('#lp-list .lp-row').length, !document.getElementById('scrim').hidden]";
/// A stand-in's liked songs and how often its "Add to playlist" dialog was opened.
const FIXTURE_LIKES_PROBE: &str = "[window.__fixture.state().liked, window.__fixture.state().dialogs]";

/// How often a track page's Play button was pressed in the stand-in Spotify.
const PRESSES_PROBE: &str = "window.__fixture.state().presses";

/// The stand-in site's own lyrics: open, and how often pressed.
const LY_SITE_PROBE: &str = "[window.__fixture.lyrics().open, window.__fixture.lyrics().presses]";
/// The lyrics panel: shown, queue shown, song, lines, lines that are buttons, timed, credit.
const LY_PROBE: &str = "(function(){var g=function(i){return document.getElementById(i)},b=g('ly-lines');return [!g('lyrics').hidden&&!g('ly-scroll').hidden,!g('queue').hidden,g('ly-for').textContent.split(' \u{b7} ')[0],b.children.length,b.querySelectorAll('button').length,b.classList.contains('timed'),g('ly-credit').textContent]})()";
const LY_LAST_PROBE: &str = "[document.getElementById('ly-for').textContent.split(' \u{b7} ')[0], document.getElementById('ly-lines').lastElementChild.textContent]";
/// Lines shown, the message, its button shown.
const LY_MSG_PROBE: &str = "(function(){var g=function(i){return document.getElementById(i)};return [!g('ly-scroll').hidden,g('ly-msg').hidden?'':g('ly-text').textContent,!g('ly-open').hidden]})()";
/// Every 50 ms for 5 s: the lit line against the dock's own clock (lines start at 1, 3, 5 .. s).
/// Within 150 ms of a line's start either line is right.
const LY_LAG_START: &str = "(function(){var o=window.__lyLag={changes:0,wrong:0},last=-2,dp=window.dp,st=null,at=0;window.dp=Object.freeze(Object.assign({},dp,{update:function(s){st=s.nowPlaying;at=performance.now();return dp.update(s)}}));var t0=performance.now();var h=setInterval(function(){if(performance.now()-t0>5000){clearInterval(h);window.dp=dp;return}if(!st||st.position==null)return;var p=st.position+(st.playing?(performance.now()-at)/1000:0);var k=Array.prototype.indexOf.call(document.getElementById('ly-lines').children,document.querySelector('#ly-lines .now'));if(k!==last){if(last>=0)o.changes++;last=k}var w=function(x){return x<1?0:Math.min(11,Math.floor((x-1)/2)+1)};if(k!==w(p-0.15)&&k!==w(p+0.15))o.wrong++},50);return 1})()";
const LY_SCROLL_PROBE: &str = "(function(){var f=document.getElementById('ly-follow'),r=[!f.hidden];document.getElementById('ly-scroll').dispatchEvent(new WheelEvent('wheel',{deltaY:40}));r.push(!f.hidden);f.click();r.push(!f.hidden);return r})()";
/// Every 30 ms: do words on show belong to the song named above them?
const LY_STALE_START: &str = "(function(){var o=window.__lyStale={looks:0,wrong:0};clearInterval(window.__lyStaleT);window.__lyStaleT=setInterval(function(){var g=function(i){return document.getElementById(i)};if(g('lyrics').hidden)return;o.looks++;if(!g('ly-scroll').hidden&&g('ly-lines').lastElementChild.textContent!=='This was '+g('ly-for').textContent.split(' \u{b7} ')[0])o.wrong++},30)})()";

/// The stand-in liked `want` and never opened its dialog.
fn fixture_liked(c: &Ctx, key: &str, want: &str) -> bool {
    let v: serde_json::Value = serde_json::from_str(c.scripts.get(key).map(String::as_str).unwrap_or("null")).unwrap_or_default();
    v[0].as_array().is_some_and(|l| l.iter().any(|t| t == want)) && v[1] == 0
}

fn like_status(a: &App) -> Option<LikeStatus> {
    a.likes.finder.as_ref().map(|f| f.status.clone())
}

/// The list says saved, or it already closed itself after saving (it does 1.8 s later).
fn like_saved(a: &App) -> bool {
    matches!(like_status(a), Some(LikeStatus::Saved(_))) || (a.likes.finder.is_none() && a.likes.saved_for(Svc::Spotify, &playing_key(a)))
}

fn playing_key(a: &App) -> String {
    a.player.now_playing(0).and_then(|n| n.track).map(|t| likes::track_key(&t.title, &t.artist)).unwrap_or_default()
}

/// Re-runs a probe about once a second until it gives `want`.
fn probe_until(view: &wry::WebView, a: &App, c: &Ctx, ms: u64, key: &str, js: &str, want: &str) -> Result<(), String> {
    let got = c.scripts.get(key).cloned().unwrap_or_default();
    if got != want && ms % 1000 < 200 {
        eval_into(view, a, key, js);
    }
    ok_if(got == want, || format!("{got} want {want}"))
}

/// Songs waiting in the queue, in order, with their service.
fn queued(a: &App) -> Vec<(Svc, String)> {
    a.queue.items().iter().map(|i| (i.svc, i.title.clone())).collect()
}

fn queue_now(a: &App) -> Option<String> {
    a.queue.now().map(|n| n.item.title.clone())
}

/// Adds the `k`-th settled search result of a service to the queue, as its + button does.
fn queue_hit(a: &mut App, t: Ev, svc: Svc, k: usize) {
    let id = a.search.hits_id(svc);
    if let Some(h) = hits(a, svc).get(k) {
        a.handle(FrameCmd::QueueAdd { svc, id, idx: h.idx }, false, t);
    }
}

/// Moves a stand-in page's song to 2.5 s before its end.
fn near_end(a: &App, s: Svc) {
    let _ = view_of(a, s).evaluate_script("(function(){var a=document.querySelector('#player audio');a.currentTime=Math.max(0,a.duration-2.5)})()");
}

fn playing(a: &App, s: Svc) -> bool {
    a.player.get(s).playing
}

/// Who plays what, and the queue, for failure messages.
fn both(a: &App) -> String {
    format!(
        "ytm {} {:?} / spotify {} {:?}; queue now {:?}, waiting {:?}",
        playing(a, Svc::Ytm),
        title(a, Svc::Ytm),
        playing(a, Svc::Spotify),
        title(a, Svc::Spotify),
        queue_now(a),
        queued(a)
    )
}

/// Add-to-queue buttons in the frame's results: [YouTube Music, Spotify].
const ADD_PROBE: &str = "[document.querySelectorAll('.col[data-svc=ytm] .add').length, document.querySelectorAll('.col[data-svc=spotify] .add').length]";
/// The queue panel: shown, beside the page, rows.
const QPANEL_PROBE: &str = "[!document.getElementById('queue').hidden, document.body.classList.contains('q-beside'), document.querySelectorAll('#q-list .q-row').length]";
/// Hovers the first song row of a service page and presses Duetport's own button on it, as a
/// person does. Returns the row's title, or why not.
const INPAGE_PROBE: &str = "(function(){var r=document.querySelector('ytmusic-responsive-list-item-renderer .title a[href^=\"watch\"], main [role=row] a[href^=\"/track/\"]');if(!r)return 'no row';\
r.dispatchEvent(new PointerEvent('pointerover',{bubbles:true,composed:true}));\
var h=Array.prototype.find.call(document.documentElement.children,function(e){return e.style.getPropertyValue('z-index')==='2147483647'});\
if(!h||h.style.getPropertyValue('display')!=='block')return 'no button';h.dispatchEvent(new MouseEvent('click',{bubbles:true,composed:true}));return r.textContent.trim()})()";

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
            name: "opens on Home: every service view hidden, a deck for each",
            timeout_ms: 5_000,
            action: |a, _, _| eval_into(&a.frame, a, "home", HOME_PROBE),
            check: |a, c, ms| {
                ok_if(on_home(a), || format!("open={} {:?}", a.search.open, visible(a)))?;
                let got = c.scripts.get("home").cloned().unwrap_or_default();
                if !got.starts_with("[true,3,") && ms % 1000 < 200 {
                    eval_into(&a.frame, a, "home", HOME_PROBE);
                }
                ok_if(got.starts_with("[true,3,"), || got)
            },
        },
        Step {
            name: "picks read from both services' own home pages and shown on Home",
            timeout_ms: 12_000,
            action: |a, _, _| eval_into(&a.frame, a, "home", HOME_PROBE),
            check: |a, c, ms| {
                let (y, s) = (pick_titles(a, Svc::Ytm), pick_titles(a, Svc::Spotify));
                ok_if(y == ["Fixture Two", "Home album", "Fixture mix", "Test tones"] && s == ["Home album", "Daily fixture mix", "Test tones", "Fixture Two"], || format!("ytm={y:?} spotify={s:?}"))?;
                probe_until(&a.frame, a, c, ms, "home", HOME_PROBE, "[true,3,4,4]")
            },
        },
        Step {
            name: "opening a Spotify album pick shows it in Spotify, full size at once",
            // Without the 1 px wake undone on show, the view only fills the area after 3.2 s.
            timeout_ms: 2_500,
            action: |a, t, _| {
                if let Some((id, idx)) = pick_of(a, Svc::Spotify, "Home album") {
                    a.handle(FrameCmd::OpenPick { svc: Svc::Spotify, id, idx }, false, t);
                }
                eval_into(view_of(a, Svc::Spotify), a, "spPage", SPOTIFY_PAGE_PROBE);
            },
            check: |a, c, ms| {
                ok_if(!a.search.open && visible(a) == only(Svc::Spotify), || format!("open={} {:?}", a.search.open, visible(a)))?;
                // Opening a pick also lets the page's player load (a 1 px wake); shown, it is full size.
                fills_content(a, Svc::Spotify)?;
                probe_until(view_of(a, Svc::Spotify), a, c, ms, "spPage", SPOTIFY_PAGE_PROBE, "\"album\"")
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
            name: "its hidden page really plays (the audio moves, not just \"playing\"), then is hidden again",
            timeout_ms: 8_000,
            action: |a, _, _| eval_into(view_of(a, Svc::Ytm), a, "moving", MOVING_PROBE),
            check: |a, c, ms| {
                ok_if(a.player.shown != Svc::Ytm, || "YouTube Music is on screen; this needs it hidden".into())?;
                let got = c.scripts.get("moving").and_then(|v| v.parse::<f64>().ok());
                if !got.is_some_and(|t| t > 1.0) && ms % 1000 < 200 {
                    eval_into(view_of(a, Svc::Ytm), a, "moving", MOVING_PROBE);
                }
                ok_if(got.is_some_and(|t| t > 1.0), || format!("audio at {got:?} s"))?;
                ok_if(a.waking[Svc::Ytm.idx()].get().is_none(), || "still shown at 1 px".into())?;
                ok_if(views::is_visible(view_of(a, Svc::Ytm)) == Some(false), || "left visible".into())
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
            name: "seek: the position bar moves YouTube Music's song to 0:20 (its page takes seeks)",
            timeout_ms: 5_000,
            action: |a, t, _| {
                a.handle(FrameCmd::Seek(20.0), false, t);
                eval_into(view_of(a, Svc::Ytm), a, "seek", SEEK_PROBE);
            },
            check: |a, c, ms| {
                ok_if(a.player.now_playing(a.now_ms()).is_some_and(|n| n.can_seek), || "YouTube Music not seekable".into())?;
                let got = c.scripts.get("seek").and_then(|v| v.parse::<f64>().ok());
                if !got.is_some_and(|t| (20.0..24.0).contains(&t)) && ms % 1000 < 200 {
                    eval_into(view_of(a, Svc::Ytm), a, "seek", SEEK_PROBE);
                }
                ok_if(got.is_some_and(|t| (20.0..24.0).contains(&t)), || format!("page at {got:?} s"))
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
            name: "the dock's position bar moves Spotify's song to 0:17, between the steps of its slider",
            timeout_ms: 5_000,
            action: |a, _, c| {
                c.scripts.remove("seek");
                eval_into(&a.frame, a, "seekoff", SEEK_UI_PROBE);
            },
            check: |a, c, ms| {
                ok_if(a.player.now_playing(a.now_ms()).is_some_and(|n| n.can_seek), || "not offered".into())?;
                probe_until(&a.frame, a, c, ms, "seekoff", SEEK_UI_PROBE, "false")?;
                let got = c.scripts.get("seek").and_then(|v| v.parse::<f64>().ok());
                if got.is_none() {
                    // As a drag does it: input, then change. 567 of 1000 in 30 s is 17.01 s.
                    let _ = a.frame.evaluate_script("(function(){var s=document.getElementById('seek');if(s.dataset.t)return;s.dataset.t=1;s.value=567;s.dispatchEvent(new Event('input',{bubbles:true}));s.dispatchEvent(new Event('change',{bubbles:true}))})()");
                }
                let there = got.is_some_and(|t| (17.0..20.0).contains(&t));
                if !there && ms % 400 < 200 {
                    eval_into(view_of(a, Svc::Spotify), a, "seek", SEEK_PROBE);
                }
                ok_if(there && playing(a, Svc::Spotify), || format!("page at {got:?} s"))
            },
        },
        Step {
            name: "media key pause goes to the playing service",
            timeout_ms: 5_000,
            action: |a, _, _| a.on_smtc("pause"),
            check: |a, _, _| ok_if(!a.player.get(Svc::Spotify).playing && !a.player.get(Svc::Ytm).playing, || "still playing".into()),
        },
        Step {
            name: "a paused Spotify song takes a jump and stays paused",
            timeout_ms: 4_000,
            action: |a, t, c| {
                c.scripts.remove("seek");
                a.handle(FrameCmd::Seek(8.3), false, t);
            },
            check: |a, c, ms| {
                ok_if(ms >= 1_200, || "waiting".into())?;
                probe_until(view_of(a, Svc::Spotify), a, c, ms, "seek", "[document.querySelector('audio').currentTime, document.querySelector('audio').paused]", "[8.3,true]")?;
                ok_if(!playing(a, Svc::Spotify), || "playing".into())
            },
        },
        Step {
            name: "without Spotify's slider the position bar only shows progress",
            timeout_ms: 5_000,
            action: |a, _, c| {
                c.scripts.remove("seekoff");
                let _ = view_of(a, Svc::Spotify).evaluate_script("document.querySelector('[data-testid=playback-progressbar] input').disabled = true");
            },
            check: |a, c, ms| probe_until(&a.frame, a, c, ms, "seekoff", SEEK_UI_PROBE, "true"),
        },
        Step {
            name: "and takes jumps again once the slider is back",
            timeout_ms: 5_000,
            action: |a, _, c| {
                c.scripts.remove("seekoff");
                let _ = view_of(a, Svc::Spotify).evaluate_script("document.querySelector('[data-testid=playback-progressbar] input').disabled = false");
            },
            check: |a, c, ms| probe_until(&a.frame, a, c, ms, "seekoff", SEEK_UI_PROBE, "false"),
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
            name: "volume: Spotify at 40% plays at 16% of the site's own level; the site reads back its own value",
            timeout_ms: 4_000,
            action: |a, t, _| {
                a.handle(FrameCmd::Volume { svc: Svc::Spotify, v: 0.4 }, false, t);
                eval_into(view_of(a, Svc::Spotify), a, "vol", VOLUME_PROBE);
            },
            check: |a, c, ms| {
                ok_if(a.settings.volume(Svc::Spotify) == 0.4 && a.settings.volume(Svc::Ytm) == 1.0, || format!("{} {}", a.settings.ytm_volume, a.settings.spotify_volume))?;
                // Site sets 50%: the element plays 0.5 x 0.4 x 0.4 = 8%.
                probe_until(view_of(a, Svc::Spotify), a, c, ms, "vol", VOLUME_PROBE, "[50,80,40]")
            },
        },
        Step {
            name: "volume: YouTube Music is untouched, and its slider in the dock shows full",
            timeout_ms: 4_000,
            action: |a, _, _| {
                eval_into(view_of(a, Svc::Ytm), a, "volY", VOLUME_PROBE);
                eval_into(&a.frame, a, "volUi", VOLUME_UI_PROBE);
            },
            check: |a, c, ms| {
                probe_until(view_of(a, Svc::Ytm), a, c, ms, "volY", VOLUME_PROBE, "[50,500,100]")?;
                probe_until(&a.frame, a, c, ms, "volUi", VOLUME_UI_PROBE, r#"["100","40"]"#)
            },
        },
        Step {
            name: "volume: turning up a muted service unmutes it; back to full plays at the site's level",
            timeout_ms: 4_000,
            action: |a, t, _| {
                a.handle(FrameCmd::Mute(Svc::Spotify), false, t);
                a.handle(FrameCmd::Volume { svc: Svc::Spotify, v: 1.0 }, false, t);
                eval_into(view_of(a, Svc::Spotify), a, "vol", VOLUME_PROBE);
            },
            check: |a, c, ms| {
                ok_if(!a.player.get(Svc::Spotify).user_muted && !muted(a, Svc::Spotify), || "still muted".into())?;
                probe_until(view_of(a, Svc::Spotify), a, c, ms, "vol", VOLUME_PROBE, "[50,500,100]")
            },
        },
        Step {
            name: "volume past 100%: Spotify at 150% keeps the site's level and goes through a 1.5x boost with a limiter",
            timeout_ms: 4_000,
            action: |a, t, c| {
                c.scripts.remove("boost");
                a.handle(FrameCmd::Volume { svc: Svc::Spotify, v: 1.5 }, false, t);
            },
            check: |a, c, ms| {
                ok_if(a.settings.volume(Svc::Spotify) == 1.5, || format!("{}", a.settings.spotify_volume))?;
                probe_until(view_of(a, Svc::Spotify), a, c, ms, "boost", BOOST_PROBE, r#"[500,150,"1.5",true,true,true]"#)
            },
        },
        Step {
            name: "back to 100%: the boost is 1 and the limiter is out, so the sound is untouched",
            timeout_ms: 4_000,
            action: |a, t, c| {
                c.scripts.remove("boost");
                a.handle(FrameCmd::Volume { svc: Svc::Spotify, v: 1.0 }, false, t);
            },
            check: |a, c, ms| probe_until(view_of(a, Svc::Spotify), a, c, ms, "boost", BOOST_PROBE, r#"[500,100,"1",false,true,true]"#),
        },
        Step {
            name: "paused, the boost's audio context sleeps (a running one stalls a hidden page's timers)",
            timeout_ms: 4_000,
            action: |a, t, c| {
                c.scripts.remove("bctx");
                a.handle(FrameCmd::Pause(Some(Svc::Spotify)), false, t);
            },
            check: |a, c, ms| probe_until(view_of(a, Svc::Spotify), a, c, ms, "bctx", BOOST_CTX_PROBE, r#"["suspended",false]"#),
        },
        Step {
            name: "playing again wakes it",
            timeout_ms: 5_000,
            action: |a, t, c| {
                c.scripts.remove("bctx");
                a.handle(FrameCmd::Play(Some(Svc::Spotify)), false, t);
            },
            check: |a, c, ms| probe_until(view_of(a, Svc::Spotify), a, c, ms, "bctx", BOOST_CTX_PROBE, r#"["running",true]"#),
        },
        Step {
            name: "with ad-mute off, a Spotify ad plays out loud",
            timeout_ms: 5_000,
            action: |a, _, _| fixture_ad(a, Svc::Spotify, 3),
            check: |a, _, _| {
                ok_if(a.player.in_ad(Svc::Spotify) && !muted(a, Svc::Spotify) && a.player.get(Svc::Spotify).playing && !a.player.can_skip_ad(Svc::Spotify), || {
                    format!("in_ad={} muted={} skippable={}", a.player.in_ad(Svc::Spotify), muted(a, Svc::Spotify), a.player.can_skip_ad(Svc::Spotify))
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
            name: "Spotify ad: the position bar is off, and a jump sent anyway does not shorten it",
            timeout_ms: 6_000,
            action: |a, _, c| {
                c.scripts.remove("seekoff");
                fixture_ad(a, Svc::Spotify, 5);
                let _ = view_of(a, Svc::Spotify).evaluate_script("setTimeout(function(){window.__duetport.cmd('seek',{t:4.5})},700)");
            },
            check: |a, c, ms| {
                ok_if(ms >= 2_500, || "waiting".into())?;
                ok_if(a.player.in_ad(Svc::Spotify) && a.player.now_playing(a.now_ms()).is_some_and(|n| !n.can_seek), || "the ad is over, or jumps are offered".into())?;
                probe_until(&a.frame, a, c, ms, "seekoff", SEEK_UI_PROBE, "true")
            },
        },
        Step {
            name: "Spotify: after the ad the bar takes jumps again",
            timeout_ms: 7_000,
            action: nothing,
            check: |a, _, _| ok_if(!a.player.in_ad(Svc::Spotify) && playing(a, Svc::Spotify) && a.player.now_playing(a.now_ms()).is_some_and(|n| n.can_seek), || both(a)),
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
            name: "YouTube Music ad: the position bar is off, and a jump sent anyway does not shorten it",
            timeout_ms: 6_000,
            action: |a, _, c| {
                c.scripts.remove("seekoff");
                fixture_ad(a, Svc::Ytm, 5);
                let _ = view_of(a, Svc::Ytm).evaluate_script("setTimeout(function(){window.__duetport.cmd('seek',{t:4.5})},700)");
            },
            check: |a, c, ms| {
                ok_if(ms >= 2_500, || "waiting".into())?;
                ok_if(a.player.in_ad(Svc::Ytm) && a.player.now_playing(a.now_ms()).is_some_and(|n| !n.can_seek), || "the ad is over, or jumps are offered".into())?;
                probe_until(&a.frame, a, c, ms, "seekoff", SEEK_UI_PROBE, "true")
            },
        },
        Step {
            name: "YouTube Music: after the ad the bar takes jumps again",
            timeout_ms: 7_000,
            action: nothing,
            check: |a, _, _| ok_if(!a.player.in_ad(Svc::Ytm) && playing(a, Svc::Ytm) && a.player.now_playing(a.now_ms()).is_some_and(|n| n.can_seek), || both(a)),
        },
        Step {
            name: "a skippable YouTube Music ad: no Skip ad during its countdown",
            timeout_ms: 3_000,
            action: |a, _, _| fixture_skippable_ad(a, Svc::Ytm, 20),
            check: |a, _, _| ok_if(a.player.in_ad(Svc::Ytm) && !a.player.can_skip_ad(Svc::Ytm), || format!("in_ad={} skippable={}", a.player.in_ad(Svc::Ytm), a.player.can_skip_ad(Svc::Ytm))),
        },
        Step {
            name: "Skip ad shows in the dock once YouTube Music offers its Skip button",
            timeout_ms: 5_000,
            action: nothing,
            check: |a, c, ms| {
                ok_if(a.player.can_skip_ad(Svc::Ytm) && a.player.now_playing(a.now_ms()).is_some_and(|n| n.can_skip_ad), || "not skippable yet".into())?;
                probe_until(&a.frame, a, c, ms, "skip", SKIP_PROBE, "true")
            },
        },
        Step {
            name: "Skip ad presses YouTube Music's own Skip button: the ad ends early",
            timeout_ms: 5_000,
            action: |a, t, _| a.handle(FrameCmd::SkipAd(None), false, t),
            check: |a, _, _| {
                // The ad was 20 s long; this step gives it 5.
                ok_if(!a.player.in_ad(Svc::Ytm) && a.player.get(Svc::Ytm).playing && !a.player.can_skip_ad(Svc::Ytm), || format!("in_ad={} playing={}", a.player.in_ad(Svc::Ytm), a.player.get(Svc::Ytm).playing))
            },
        },
        Step {
            name: "an ad that ignores a scripted press: Skip ad shows once it is skippable",
            timeout_ms: 6_000,
            action: |a, t, _| {
                a.handle(FrameCmd::HomePanel(true), false, t);
                fixture_strict_ad(a, Svc::Ytm, 8);
            },
            check: |a, _, _| ok_if(on_home(a) && a.player.can_skip_ad(Svc::Ytm), || format!("home={} skippable={}", on_home(a), a.player.can_skip_ad(Svc::Ytm))),
        },
        Step {
            name: "Skip ad then brings YouTube Music's page up so its own Skip button can be pressed",
            timeout_ms: 4_000,
            action: |a, t, _| a.handle(FrameCmd::SkipAd(None), false, t),
            check: |a, _, _| {
                ok_if(a.player.in_ad(Svc::Ytm) && !a.search.open && visible(a) == only(Svc::Ytm), || {
                    format!("in_ad={} home={} {:?}", a.player.in_ad(Svc::Ytm), a.search.open, visible(a))
                })
            },
        },
        Step {
            name: "when that ad ends, Home comes back",
            timeout_ms: 10_000,
            action: nothing,
            check: |a, _, _| ok_if(!a.player.in_ad(Svc::Ytm) && on_home(a), || format!("in_ad={} home={}", a.player.in_ad(Svc::Ytm), on_home(a))),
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
            name: "Home decks show each service's track, the playing one marked",
            timeout_ms: 5_000,
            action: |a, _, _| eval_into(&a.frame, a, "decks", DECKS_PROBE),
            check: |a, c, ms| {
                let want = serde_json::to_string(&json!([[title(a, Svc::Ytm), true], [title(a, Svc::Spotify), false]])).unwrap();
                probe_until(&a.frame, a, c, ms, "decks", DECKS_PROBE, &want)
            },
        },
        Step {
            name: "the player dock's zone is 108 px tall, 12 px around the dock",
            timeout_ms: 3_000,
            action: |a, _, _| eval_into(&a.frame, a, "dock", DOCK_PROBE),
            check: |a, c, ms| probe_until(&a.frame, a, c, ms, "dock", DOCK_PROBE, "108"),
        },
        Step {
            name: "the smallest window (720 x 460) keeps the whole dock inside it; the rail shows icons only",
            timeout_ms: 5_000,
            action: |a, _, _| {
                a.window.set_inner_size(tao::dpi::LogicalSize::new(720.0, 460.0));
                eval_into(&a.frame, a, "short", SHORT_PROBE);
            },
            check: |a, c, ms| probe_until(&a.frame, a, c, ms, "short", SHORT_PROBE, "[true,true]"),
        },
        Step {
            name: "back at 1280 x 820 the rail labels return",
            timeout_ms: 5_000,
            action: |a, _, _| {
                a.window.set_inner_size(tao::dpi::LogicalSize::new(1280.0, 820.0));
                eval_into(&a.frame, a, "short", SHORT_PROBE);
            },
            check: |a, c, ms| probe_until(&a.frame, a, c, ms, "short", SHORT_PROBE, "[true,false]"),
        },
        Step {
            name: "hearts show for the playing song; it is not liked in YouTube Music yet",
            timeout_ms: 5_000,
            action: |a, _, _| eval_into(&a.frame, a, "hearts", HEARTS_PROBE),
            check: |a, c, ms| {
                let liked = a.player.now_playing(0).and_then(|n| n.liked);
                ok_if(liked == Some(false), || format!("liked {liked:?}"))?;
                probe_until(&a.frame, a, c, ms, "hearts", HEARTS_PROBE, "[true,false,false]")
            },
        },
        Step {
            name: "the YouTube Music heart presses that site's own like button for the playing song",
            timeout_ms: 5_000,
            action: |a, t, c| {
                a.handle(FrameCmd::Like { svc: Svc::Ytm, q: None }, false, t);
                c.scripts.remove("hearts");
            },
            check: |a, c, ms| {
                let liked = a.player.now_playing(0).and_then(|n| n.liked);
                ok_if(liked == Some(true), || format!("liked {liked:?}"))?;
                probe_until(&a.frame, a, c, ms, "hearts", HEARTS_PROBE, "[true,true,false]")
            },
        },
        Step {
            name: "pressing it again does not undo the like",
            timeout_ms: 4_000,
            action: |a, t, _| {
                a.handle(FrameCmd::Like { svc: Svc::Ytm, q: None }, false, t);
                eval_into(view_of(a, Svc::Ytm), a, "ytmLikes", FIXTURE_LIKES_PROBE);
            },
            check: |a, c, ms| {
                if ms < 1_500 {
                    return Err("waiting".into());
                }
                let want = title(a, Svc::Ytm);
                if ms % 1000 < 200 {
                    eval_into(view_of(a, Svc::Ytm), a, "ytmLikes", FIXTURE_LIKES_PROBE);
                }
                let liked = a.player.now_playing(0).and_then(|n| n.liked);
                ok_if(liked == Some(true) && fixture_liked(c, "ytmLikes", &want), || format!("liked {liked:?}, page {:?}", c.scripts.get("ytmLikes")))
            },
        },
        Step {
            name: "the Spotify heart lists Spotify's top song matches; the service page steps aside, drawn outside the window",
            timeout_ms: 8_000,
            action: |a, t, c| {
                c.stash.insert("visibleBefore", format!("{:?}", visible(a)));
                eval_into(view_of(a, Svc::Spotify), a, "spHrefBefore", "location.href");
                a.handle(FrameCmd::Like { svc: Svc::Spotify, q: None }, false, t);
                eval_into(&a.frame, a, "likeList", LIKE_LIST_PROBE);
            },
            check: |a, c, ms| {
                let f = a.likes.finder.as_ref().ok_or("no list")?;
                let want_q = likes::like_query(Svc::Ytm, &title(a, Svc::Ytm), &a.player.get(Svc::Ytm).meta.as_ref().map(|t| t.artist.clone()).unwrap_or_default());
                ok_if(Some(&f.query) == want_q.as_ref(), || format!("query {:?} want {want_q:?}", f.query))?;
                ok_if(f.status == LikeStatus::Ready && f.matches.len() == 3 && f.matches.iter().filter(|m| m.liked).count() == 1, || format!("{:?} {} matches", f.status, f.matches.len()))?;
                // A hidden page draws nothing, and Spotify then draws no like buttons (2026-12-20):
                // the page searching stays shown, but past the window's right edge.
                let width = a.window.inner_size().width as i32;
                let x = view_of(a, Svc::Spotify).bounds().ok().map(|b| b.position.to_physical::<i32>(1.0).x);
                ok_if(visible(a) == only(Svc::Spotify) && x.is_some_and(|x| x >= width), || format!("views {:?} spotify at x={x:?} of {width}", visible(a)))?;
                probe_until(&a.frame, a, c, ms, "likeList", LIKE_LIST_PROBE, "[true,3,true]")
            },
        },
        Step {
            name: "picking a match likes it in Spotify (its own button), and the Spotify heart fills",
            timeout_ms: 8_000,
            action: |a, t, c| {
                if let Some(f) = a.likes.finder.clone()
                    && let Some(m) = f.matches.iter().find(|m| !m.liked)
                {
                    c.stash.insert("want", m.title.clone());
                    a.handle(FrameCmd::LikePick { id: f.id, idx: m.idx }, false, t);
                }
                c.scripts.remove("hearts");
                eval_into(view_of(a, Svc::Spotify), a, "spLikes", FIXTURE_LIKES_PROBE);
            },
            check: |a, c, ms| {
                let want = c.stash.get("want").cloned().unwrap_or_default();
                if ms % 1000 < 200 {
                    eval_into(view_of(a, Svc::Spotify), a, "spLikes", FIXTURE_LIKES_PROBE);
                }
                ok_if(like_saved(a), || format!("{:?}", like_status(a)))?;
                ok_if(fixture_liked(c, "spLikes", &want), || format!("page {:?} want {want:?}", c.scripts.get("spLikes")))?;
                ok_if(a.likes.saved_for(Svc::Spotify, &playing_key(a)), || "not remembered".into())?;
                probe_until(&a.frame, a, c, ms, "hearts", HEARTS_PROBE, "[true,true,true]")
            },
        },
        Step {
            name: "the like list closes by itself; the views are back as they were, Spotify's page where it was",
            timeout_ms: 5_000,
            action: nothing,
            check: |a, c, ms| {
                let before = c.stash.get("visibleBefore").cloned().unwrap_or_default();
                ok_if(a.likes.finder.is_none() && format!("{:?}", visible(a)) == before, || format!("list open {}, views {:?} want {before}", a.likes.finder.is_some(), visible(a)))?;
                let href = c.scripts.get("spHrefBefore").cloned().unwrap_or_default();
                ok_if(href.len() > 2, || "no address read before".into())?;
                probe_until(view_of(a, Svc::Spotify), a, c, ms, "spHref", "location.href", &href)
            },
        },
        Step {
            name: "the list again: a match already in Liked Songs is not pressed (Spotify would open a dialog)",
            timeout_ms: 8_000,
            action: |a, t, _| a.handle(FrameCmd::Like { svc: Svc::Spotify, q: Some("already liked".into()) }, false, t),
            check: |a, _, _| {
                let f = a.likes.finder.as_ref().ok_or("no list")?;
                ok_if(f.query == "already liked" && f.status == LikeStatus::Ready && f.matches.iter().any(|m| m.liked), || format!("{:?} {:?}", f.query, f.status))
            },
        },
        Step {
            name: "picking it counts as liked at once, with no press on the page",
            timeout_ms: 4_000,
            action: |a, t, c| {
                if let Some(f) = a.likes.finder.clone()
                    && let Some(m) = f.matches.iter().find(|m| m.liked)
                {
                    c.stash.insert("want", m.title.clone());
                    a.handle(FrameCmd::LikePick { id: f.id, idx: m.idx }, false, t);
                }
                eval_into(view_of(a, Svc::Spotify), a, "spLikes", FIXTURE_LIKES_PROBE);
            },
            check: |a, c, ms| {
                let want = c.stash.get("want").cloned().unwrap_or_default();
                if ms % 1000 < 200 {
                    eval_into(view_of(a, Svc::Spotify), a, "spLikes", FIXTURE_LIKES_PROBE);
                }
                ok_if(like_saved(a) && fixture_liked(c, "spLikes", &want), || format!("{:?} page {:?}", like_status(a), c.scripts.get("spLikes")))
            },
        },
        Step {
            name: "a new list with the user's own words searches those",
            timeout_ms: 8_000,
            action: |a, t, _| a.handle(FrameCmd::Like { svc: Svc::Spotify, q: Some("my own words".into()) }, false, t),
            check: |a, _, _| {
                let f = a.likes.finder.as_ref().ok_or("no list")?;
                ok_if(f.query == "my own words" && f.status == LikeStatus::Ready && f.matches.len() == 3, || format!("{:?} {:?}", f.query, f.status))
            },
        },
        Step {
            name: "a heart pressed again just as its list closes still finds songs",
            timeout_ms: 8_000,
            action: |a, t, _| {
                a.handle(FrameCmd::LikeClose, false, t);
                a.handle(FrameCmd::Like { svc: Svc::Spotify, q: Some("again".into()) }, false, t);
            },
            check: |a, _, _| {
                let f = a.likes.finder.as_ref().ok_or("no list")?;
                ok_if(f.query == "again" && f.status == LikeStatus::Ready && f.matches.len() == 3, || format!("{:?} {:?}", f.query, f.status))
            },
        },
        Step {
            name: "closing the list (Esc, X or a click outside) brings the views back",
            timeout_ms: 3_000,
            action: |a, t, _| a.handle(FrameCmd::LikeClose, false, t),
            check: |a, c, _| {
                let before = c.stash.get("visibleBefore").cloned().unwrap_or_default();
                ok_if(a.likes.finder.is_none() && format!("{:?}", visible(a)) == before, || format!("views {:?} want {before}", visible(a)))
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
            action: |a, t, _| a.handle(FrameCmd::HomePanel(true), false, t),
            check: |a, _, _| ok_if(a.search.open && visible(a) == HIDDEN, || format!("open={} {:?}", a.search.open, visible(a))),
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
                ok_if(a.search.query() == "nothing" && empty == [true; Svc::COUNT], || format!("query={:?} {}", a.search.query(), sides(a)))
            },
        },
        Step {
            name: "results and Home scroll as one page: one scroll area, not one per list",
            timeout_ms: 3_000,
            action: |a, _, _| eval_into(&a.frame, a, "scroll", SCROLL_PROBE),
            check: |a, c, ms| probe_until(&a.frame, a, c, ms, "scroll", SCROLL_PROBE, "[1,true]"),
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
                    !want.is_empty() && sp.playing && title(a, Svc::Spotify) == want && !a.player.get(Svc::Ytm).playing && !a.search.open && visible(a) == only(Svc::Spotify),
                    || format!("want={want:?} title={:?} playing={} ytm_playing={} open={} {:?}", title(a, Svc::Spotify), sp.playing, a.player.get(Svc::Ytm).playing, a.search.open, visible(a)),
                )
            },
        },
        Step {
            name: "picking a YouTube Music album opens its page in place, no reload",
            timeout_ms: 6_000,
            action: |a, t, c| {
                a.handle(FrameCmd::HomePanel(true), false, t);
                pick_first(a, t, c, Svc::Ytm, Kind::Album, 0);
                eval_into(view_of(a, Svc::Ytm), a, "ytmPage", YTM_PAGE_PROBE);
            },
            check: |a, c, ms| {
                probe_until(view_of(a, Svc::Ytm), a, c, ms, "ytmPage", YTM_PAGE_PROBE, r#"["album",5]"#)?;
                ok_if(!a.search.open && visible(a) == only(Svc::Ytm), || format!("open={} {:?}", a.search.open, visible(a)))
            },
        },
        Step {
            name: "Ctrl+K inside a service page opens search",
            timeout_ms: 3_000,
            action: |a, _, _| {
                let _ = view_of(a, Svc::Ytm).evaluate_script("window.dispatchEvent(new KeyboardEvent('keydown', { key: 'k', ctrlKey: true, bubbles: true }))");
            },
            check: |a, _, _| ok_if(a.search.open && visible(a) == HIDDEN, || format!("open={} {:?}", a.search.open, visible(a))),
        },
        Step {
            name: "closing search shows the service again",
            timeout_ms: 3_000,
            action: |a, t, _| a.handle(FrameCmd::HomePanel(false), false, t),
            check: |a, _, _| ok_if(!a.search.open && visible(a) == only(Svc::Ytm), || format!("open={} {:?}", a.search.open, visible(a))),
        },
        Step {
            name: "settings panel hides the service views",
            timeout_ms: 3_000,
            action: |a, t, _| a.handle(FrameCmd::SettingsPanel(true), false, t),
            check: |a, _, _| {
                let v = Svc::ALL.map(|s| views::is_visible(view_of(a, s)));
                ok_if(v == HIDDEN, || format!("{v:?}"))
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
                let v = Svc::ALL.map(|s| views::is_visible(view_of(a, s)));
                ok_if(v == only(Svc::Spotify), || format!("{v:?}"))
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
            check: |a, _, _| fills_content(a, Svc::Spotify),
        },
        Step {
            name: "a Spotify track pick opens its track page and plays; listed after 5 s",
            timeout_ms: 14_000,
            action: |a, t, _| {
                a.handle(FrameCmd::HomePanel(true), false, t);
                if let Some((id, idx)) = pick_of(a, Svc::Spotify, "Fixture Two") {
                    a.handle(FrameCmd::OpenPick { svc: Svc::Spotify, id, idx }, false, t);
                }
            },
            check: |a, _, _| {
                let listed = a.history.recent(12).iter().any(|p| p.svc == Svc::Spotify && p.title == "Fixture Two" && p.link.as_deref() == Some("/track/fixture02"));
                ok_if(on_home(a) && a.player.get(Svc::Spotify).playing && title(a, Svc::Spotify) == "Fixture Two" && listed, || {
                    format!("home={} playing={} title={:?} listed={listed}", on_home(a), a.player.get(Svc::Spotify).playing, title(a, Svc::Spotify))
                })
            },
        },
        Step {
            name: "a song pick plays in its service and Home stays up (page left home: its own link)",
            timeout_ms: 8_000,
            action: |a, t, _| {
                a.handle(FrameCmd::HomePanel(true), false, t);
                if let Some((id, idx)) = pick_of(a, Svc::Ytm, "Fixture Two") {
                    a.handle(FrameCmd::OpenPick { svc: Svc::Ytm, id, idx }, false, t);
                }
            },
            check: |a, _, _| {
                ok_if(on_home(a) && a.player.get(Svc::Ytm).playing && title(a, Svc::Ytm) == "Fixture Two", || {
                    format!("home={} playing={} title={:?}", on_home(a), a.player.get(Svc::Ytm).playing, title(a, Svc::Ytm))
                })
            },
        },
        Step {
            name: "Jump back in lists what played in both services; Your listening splits the time",
            timeout_ms: 8_000,
            action: |a, _, _| eval_into(&a.frame, a, "recent", RECENT_PROBE),
            check: |a, c, ms| {
                let svcs: Vec<Svc> = a.history.recent(12).iter().map(|p| p.svc).collect();
                let st = a.history.stats(0);
                ok_if(svcs.contains(&Svc::Ytm) && svcs.contains(&Svc::Spotify) && st.per_svc[0] > 0.0 && st.per_svc[1] > 0.0, || format!("recent={svcs:?} stats={st:?}"))?;
                let got = c.scripts.get("recent").cloned().unwrap_or_default();
                let ok = got.starts_with('[') && !got.starts_with("[0,") && got.ends_with(",true,true]");
                if !ok && ms % 1000 < 200 {
                    eval_into(&a.frame, a, "recent", RECENT_PROBE);
                }
                ok_if(ok, || got)
            },
        },
        Step {
            name: "This week / All time: one tab stop, arrow keys move the choice",
            timeout_ms: 3_000,
            action: |a, _, _| eval_into(&a.frame, a, "radio", RADIO_PROBE),
            check: |_, c, _| {
                let got = c.scripts.get("radio").cloned().unwrap_or_default();
                ok_if(got == r#"["all","true",0,-1]"#, || got)
            },
        },
        Step {
            name: "playing a Spotify track again from Jump back in",
            timeout_ms: 8_000,
            action: |a, t, c| {
                // A stand-in track with its own track page (search results have none). Spotify
                // is paused now (YouTube Music took over), so playing again is the proof.
                c.stash.remove("want");
                let p = a.history.recent(12).into_iter().find(|p| p.svc == Svc::Spotify && p.link.as_deref().is_some_and(|l| l.starts_with("/track/fixture0"))).cloned();
                if let Some(p) = p {
                    c.stash.insert("want", p.title.clone());
                    a.handle(FrameCmd::Replay { svc: Svc::Spotify, link: p.link.unwrap() }, false, t);
                }
            },
            check: |a, c, _| {
                let want = c.stash.get("want").cloned().unwrap_or_default();
                ok_if(!want.is_empty() && a.player.get(Svc::Spotify).playing && title(a, Svc::Spotify) == want && on_home(a), || {
                    format!("want={want:?} title={:?} playing={} home={}", title(a, Svc::Spotify), a.player.get(Svc::Spotify).playing, on_home(a))
                })
            },
        },
        Step {
            name: "listening history off: nothing more is recorded",
            timeout_ms: 9_000,
            action: |a, _, c| {
                a.set_setting("history", false);
                c.stash.insert("plays", a.history.len().to_string());
                c.stash.insert("secs", a.history.stats(0).secs.to_string());
            },
            check: |a, c, ms| {
                let same = c.stash.get("plays") == Some(&a.history.len().to_string()) && c.stash.get("secs") == Some(&a.history.stats(0).secs.to_string());
                ok_if(same && a.history.current().is_none(), || format!("plays {:?} -> {}", c.stash.get("plays"), a.history.len()))?;
                ok_if(a.player.now_playing(a.now_ms()).is_some_and(|n| n.playing), || "nothing playing, so nothing to record".into())?;
                ok_if(ms >= 6_000, || "still watching".into())
            },
        },
        Step {
            name: "clearing listening history empties it, on disk too",
            timeout_ms: 3_000,
            action: |a, t, _| {
                a.set_setting("history", true);
                a.handle(FrameCmd::ClearHistory, false, t);
            },
            check: |a, _, _| {
                let (disk, _) = duetport_core::history::History::load(&a.history_path);
                ok_if(a.history.is_empty() && disk.is_empty() && a.history_path.exists(), || format!("memory={} disk={}", a.history.len(), disk.len()))
            },
        },
        // ---- the mixed queue ------------------------------------------------------------------
        Step {
            name: "queue: song results carry an add button, other results none",
            timeout_ms: 10_000,
            action: |a, t, _| {
                a.handle(FrameCmd::HomePanel(true), false, t);
                a.handle(FrameCmd::Search("queue".into()), false, t);
                eval_into(&a.frame, a, "add", ADD_PROBE);
            },
            check: |a, c, ms| {
                ok_if(hits(a, Svc::Ytm).len() == 5 && hits(a, Svc::Spotify).len() == 4, || sides(a))?;
                probe_until(&a.frame, a, c, ms, "add", ADD_PROBE, "[3,3]")
            },
        },
        Step {
            name: "adding songs from both services queues them in order, saved to disk",
            timeout_ms: 3_000,
            action: |a, t, _| {
                queue_hit(a, t, Svc::Ytm, 0);
                queue_hit(a, t, Svc::Spotify, 1);
                queue_hit(a, t, Svc::Ytm, 1);
            },
            check: |a, _, _| {
                let want = vec![(Svc::Ytm, "queue top song".to_string()), (Svc::Spotify, "queue song one".into()), (Svc::Ytm, "queue song one".into())];
                ok_if(queued(a) == want, || format!("{:?}", queued(a)))?;
                let (disk, _) = duetport_core::queue::Queue::load(&a.queue_path);
                ok_if(disk.items() == a.queue.items(), || format!("disk has {} songs", disk.items().len()))
            },
        },
        Step {
            name: "the queue panel opens beside Spotify's page; the page gives up its width",
            timeout_ms: 3_000,
            action: |a, t, _| {
                a.handle(FrameCmd::Show(Svc::Spotify), false, t);
                a.handle(FrameCmd::QueuePanel(true), false, t);
                eval_into(&a.frame, a, "qpanel", QPANEL_PROBE);
            },
            check: |a, c, ms| {
                let size = a.window.inner_size();
                let scale = a.window.scale_factor();
                let want = views::rect(with_queue(main_layout(size.width, size.height, scale), scale).content);
                let got = view_of(a, Svc::Spotify).bounds().ok();
                ok_if(a.queue.open && a.queue_beside() && visible(a) == only(Svc::Spotify), || format!("open={} beside={} {:?}", a.queue.open, a.queue_beside(), visible(a)))?;
                ok_if(got.as_ref().is_some_and(|g| g.position == want.position && g.size == want.size), || format!("{got:?} want {want:?}"))?;
                probe_until(&a.frame, a, c, ms, "qpanel", QPANEL_PROBE, "[true,true,3]")
            },
        },
        Step {
            name: "in a narrow window the panel covers the page instead, and the page is hidden",
            timeout_ms: 4_000,
            action: |a, _, _| {
                a.window.set_inner_size(tao::dpi::LogicalSize::new(820.0, 700.0));
                eval_into(&a.frame, a, "qpanel", QPANEL_PROBE);
            },
            check: |a, c, ms| {
                ok_if(!a.queue_beside() && visible(a) == HIDDEN, || format!("beside={} {:?}", a.queue_beside(), visible(a)))?;
                probe_until(&a.frame, a, c, ms, "qpanel", QPANEL_PROBE, "[true,false,3]")
            },
        },
        Step {
            name: "playing a queued song from the panel starts it in its service; the window stays on Spotify",
            timeout_ms: 8_000,
            action: |a, t, _| {
                a.window.set_inner_size(tao::dpi::LogicalSize::new(1280.0, 820.0));
                if let Some(id) = a.queue.items().first().map(|i| i.id) {
                    a.handle(FrameCmd::QueuePlay(id), false, t);
                }
            },
            check: |a, _, _| {
                let ok = playing(a, Svc::Ytm) && title(a, Svc::Ytm) == "queue top song" && !playing(a, Svc::Spotify) && queue_now(a).as_deref() == Some("queue top song");
                ok_if(ok && queued(a).len() == 2 && a.player.shown == Svc::Spotify, || format!("{} shown={:?}", both(a), a.player.shown))
            },
        },
        Step {
            name: "hand-off: YouTube Music is held before its end and Spotify's queued song plays",
            timeout_ms: 8_000,
            action: |a, _, _| near_end(a, Svc::Ytm),
            check: |a, _, _| {
                // Held: YouTube Music still shows the queued song (it did not roll on to its own next).
                let ok = playing(a, Svc::Spotify) && title(a, Svc::Spotify) == "queue song one" && !playing(a, Svc::Ytm) && title(a, Svc::Ytm) == "queue top song";
                ok_if(ok && a.player.shown == Svc::Spotify, || format!("{} shown={:?}", both(a), a.player.shown))
            },
        },
        Step {
            name: "hand-off back: Spotify is held before its end and YouTube Music's queued song plays",
            timeout_ms: 8_000,
            action: |a, _, _| near_end(a, Svc::Spotify),
            check: |a, _, _| {
                let ok = playing(a, Svc::Ytm) && title(a, Svc::Ytm) == "queue song one" && !playing(a, Svc::Spotify) && title(a, Svc::Spotify) == "queue song one";
                ok_if(ok && queued(a).is_empty(), || both(a))
            },
        },
        Step {
            name: "the queue ran out: the service carries on with its own next song",
            timeout_ms: 8_000,
            action: |a, _, _| near_end(a, Svc::Ytm),
            check: |a, _, _| ok_if(playing(a, Svc::Ytm) && title(a, Svc::Ytm) == "Fixture Two" && !a.queue.wants_hold(), || both(a)),
        },
        Step {
            name: "Next goes to the queued song while one waits",
            timeout_ms: 8_000,
            action: |a, t, _| {
                queue_hit(a, t, Svc::Spotify, 2);
                a.handle(FrameCmd::Next(None), false, t);
            },
            check: |a, _, _| ok_if(playing(a, Svc::Spotify) && title(a, Svc::Spotify) == "queue song two" && !playing(a, Svc::Ytm) && queued(a).is_empty(), || both(a)),
        },
        Step {
            name: "a song started by hand plays at once; the queued song waits",
            timeout_ms: 8_000,
            action: |a, t, _| {
                queue_hit(a, t, Svc::Ytm, 0);
                a.handle(FrameCmd::Replay { svc: Svc::Spotify, link: "/track/fixture02".into() }, false, t);
            },
            check: |a, _, _| ok_if(playing(a, Svc::Spotify) && title(a, Svc::Spotify) == "Fixture Two" && queued(a) == [(Svc::Ytm, "queue top song".to_string())], || both(a)),
        },
        Step {
            name: "two Spotify songs started in quick succession: its page still goes back to where it was",
            timeout_ms: 6_000,
            action: |_, _, c| {
                c.scripts.remove("where");
            },
            check: |a, c, ms| probe_until(view_of(a, Svc::Spotify), a, c, ms, "where", "location.pathname.indexOf('/track/') < 0 && location.search.indexOf('autoplay_ok') < 0", "true"),
        },
        Step {
            name: "the position bar moved close to that song's end: the queue goes on after it",
            timeout_ms: 8_000,
            action: |a, t, _| a.handle(FrameCmd::Seek(27.5), false, t),
            check: |a, _, _| ok_if(playing(a, Svc::Ytm) && title(a, Svc::Ytm) == "queue top song" && !playing(a, Svc::Spotify) && title(a, Svc::Spotify) == "Fixture Two", || both(a)),
        },
        Step {
            name: "an ad at a song's end plays in full; the queued song starts after it",
            timeout_ms: 15_000,
            action: |a, t, c| {
                queue_hit(a, t, Svc::Spotify, 1);
                near_end(a, Svc::Ytm);
                fixture_ad(a, Svc::Ytm, 3);
                c.stash.insert("t0", a.now_ms().to_string());
            },
            check: |a, c, _| {
                let t0: u64 = c.stash.get("t0").and_then(|s| s.parse().ok()).unwrap_or(u64::MAX);
                let after = a.queue_started_ms.map(|s| s.saturating_sub(t0));
                ok_if(playing(a, Svc::Spotify) && title(a, Svc::Spotify) == "queue song one", || both(a))?;
                ok_if(after.is_some_and(|ms| ms >= 3_000), || format!("queued song asked for {after:?} ms after the 3 s ad began"))
            },
        },
        Step {
            name: "sleep timer \"end of this song\": pauses at the song's end and starts nothing",
            timeout_ms: 8_000,
            action: |a, t, _| {
                queue_hit(a, t, Svc::Ytm, 1);
                a.handle(FrameCmd::Sleep(duetport_core::sleep::SleepSet::EndOfSong), false, t);
                near_end(a, Svc::Spotify);
            },
            check: |a, _, _| {
                let ok = !playing(a, Svc::Spotify) && !playing(a, Svc::Ytm) && title(a, Svc::Spotify) == "queue song one";
                ok_if(ok && queued(a) == [(Svc::Ytm, "queue song one".to_string())] && a.sleep == duetport_core::sleep::Sleep::Off, || format!("{} sleep={:?}", both(a), a.sleep))
            },
        },
        Step {
            name: "the queue starts from the panel again",
            timeout_ms: 8_000,
            action: |a, t, _| {
                if let Some(id) = a.queue.items().first().map(|i| i.id) {
                    a.handle(FrameCmd::QueuePlay(id), false, t);
                }
            },
            check: |a, _, _| ok_if(playing(a, Svc::Ytm) && title(a, Svc::Ytm) == "queue song one", || both(a)),
        },
        Step {
            name: "the timed sleep timer pauses playback when it is due",
            timeout_ms: 5_000,
            action: |a, _, _| a.sleep = duetport_core::sleep::Sleep::At(a.now_ms() + 1_500),
            check: |a, _, ms| ok_if(ms >= 1_500 && !playing(a, Svc::Ytm) && a.sleep == duetport_core::sleep::Sleep::Off, || format!("{} sleep={:?}", both(a), a.sleep)),
        },
        Step {
            name: "service pages list songs for the in-page button",
            timeout_ms: 10_000,
            action: |a, t, _| {
                a.handle(FrameCmd::HomePanel(true), false, t);
                a.handle(FrameCmd::Search("inpage".into()), false, t);
            },
            check: |a, _, _| ok_if(hits(a, Svc::Ytm).len() == 5 && hits(a, Svc::Spotify).len() == 4, || sides(a)),
        },
        Step {
            name: "Duetport's button on a song row inside each service page adds that song",
            timeout_ms: 4_000,
            action: |a, _, c| {
                c.stash.insert("n", a.queue.items().len().to_string());
                eval_into(view_of(a, Svc::Ytm), a, "inYtm", INPAGE_PROBE);
                eval_into(view_of(a, Svc::Spotify), a, "inSpo", INPAGE_PROBE);
            },
            check: |a, c, _| {
                let (y, s) = (c.scripts.get("inYtm").cloned().unwrap_or_default(), c.scripts.get("inSpo").cloned().unwrap_or_default());
                ok_if(y == "\"inpage song one\"" && s == "\"inpage top song\"", || format!("ytm={y} spotify={s}"))?;
                let n: usize = c.stash.get("n").and_then(|s| s.parse().ok()).unwrap_or(0);
                let added = queued(a).into_iter().skip(n).collect::<Vec<_>>();
                let want = [(Svc::Ytm, "inpage song one".to_string()), (Svc::Spotify, "inpage top song".to_string())];
                ok_if(added.len() == 2 && want.iter().all(|w| added.contains(w)), || format!("added {added:?}"))
            },
        },
        Step {
            name: "a Spotify song asked for while the page is not ready is asked for once more",
            timeout_ms: 16_000,
            action: |a, t, _| a.handle(FrameCmd::Replay { svc: Svc::Spotify, link: "/track/fxlateone".into() }, false, t),
            check: |a, _, _| ok_if(playing(a, Svc::Spotify) && title(a, Svc::Spotify) == "Song fxlateone", || both(a)),
        },
        Step {
            name: "a list with songs Spotify does not start by itself",
            timeout_ms: 10_000,
            action: |a, t, _| {
                a.handle(FrameCmd::QueueClear, false, t);
                a.handle(FrameCmd::Search("quiet".into()), false, t);
            },
            check: |a, _, _| ok_if(a.queue.items().is_empty() && hits(a, Svc::Spotify).iter().any(|h| h.title == "quiet song one"), || sides(a)),
        },
        Step {
            name: "a Spotify song the site does not start by itself gets its Play button pressed, once",
            timeout_ms: 9_000,
            action: |a, t, c| {
                eval_into(view_of(a, Svc::Spotify), a, "presses0", PRESSES_PROBE);
                queue_hit(a, t, Svc::Spotify, 1);
                if let Some(id) = a.queue.items().first().map(|i| i.id) {
                    a.handle(FrameCmd::QueuePlay(id), false, t);
                }
                c.scripts.remove("presses");
            },
            check: |a, c, ms| {
                ok_if(playing(a, Svc::Spotify) && title(a, Svc::Spotify) == "quiet song one", || both(a))?;
                let want = c.scripts.get("presses0").and_then(|s| s.parse::<u32>().ok()).map_or(String::new(), |n| (n + 1).to_string());
                probe_until(view_of(a, Svc::Spotify), a, c, ms, "presses", PRESSES_PROBE, &want)
            },
        },
        Step {
            name: "a list with a song that stops by itself at its start",
            timeout_ms: 10_000,
            action: |a, t, _| a.handle(FrameCmd::Search("stops".into()), false, t),
            check: |a, _, _| ok_if(hits(a, Svc::Spotify).iter().any(|h| h.title == "stops song one"), || sides(a)),
        },
        Step {
            name: "a queued song that stops by itself just after its start plays on",
            timeout_ms: 12_000,
            action: |a, t, _| {
                queue_hit(a, t, Svc::Spotify, 1);
                if let Some(id) = a.queue.items().first().map(|i| i.id) {
                    a.handle(FrameCmd::QueuePlay(id), false, t);
                }
            },
            check: |a, _, _| {
                let pos = a.player.position_now(Svc::Spotify, a.now_ms()).unwrap_or(0.0);
                ok_if(playing(a, Svc::Spotify) && title(a, Svc::Spotify) == "stops song one" && pos > 2.5, || format!("{} at {pos:.1} s", both(a)))
            },
        },
        Step {
            name: "another queued song starts",
            timeout_ms: 9_000,
            action: |a, t, _| {
                queue_hit(a, t, Svc::Spotify, 2);
                if let Some(id) = a.queue.items().first().map(|i| i.id) {
                    a.handle(FrameCmd::QueuePlay(id), false, t);
                }
            },
            check: |a, _, _| ok_if(playing(a, Svc::Spotify) && title(a, Svc::Spotify) == "stops song two", || both(a)),
        },
        Step {
            name: "paused by the user right after its start, it stays paused",
            timeout_ms: 5_000,
            action: |a, t, _| a.handle(FrameCmd::Pause(Some(Svc::Spotify)), false, t),
            check: |a, _, ms| ok_if(ms >= 3_000 && !playing(a, Svc::Spotify), || both(a)),
        },
        Step {
            name: "Clear empties the queue, on disk too; the panel closes",
            timeout_ms: 3_000,
            action: |a, t, _| {
                a.handle(FrameCmd::QueueClear, false, t);
                a.handle(FrameCmd::QueuePanel(false), false, t);
                a.handle(FrameCmd::HomePanel(false), false, t);
            },
            check: |a, _, _| {
                let (disk, _) = duetport_core::queue::Queue::load(&a.queue_path);
                ok_if(a.queue.items().is_empty() && disk.items().is_empty() && !a.queue.open && !a.queue.wants_hold(), || format!("memory={} disk={} open={}", a.queue.items().len(), disk.items().len(), a.queue.open))
            },
        },
        // ---- lyrics -------------------------------------------------------------------------------
        Step {
            name: "lyrics: closed, no page's lyrics were ever opened",
            timeout_ms: 6_000,
            action: |a, t, c| {
                a.handle(FrameCmd::QueueClear, false, t);
                a.handle(FrameCmd::HomePanel(false), false, t);
                a.handle(FrameCmd::Show(Svc::Spotify), false, t);
                a.handle(FrameCmd::Replay { svc: Svc::Spotify, link: "/track/fixture01".into() }, false, t);
                for k in ["lySite", "lySiteY"] {
                    c.scripts.remove(k);
                }
            },
            check: |a, c, ms| {
                ok_if(playing(a, Svc::Spotify) && title(a, Svc::Spotify) == "Fixture One", || both(a))?;
                probe_until(view_of(a, Svc::Spotify), a, c, ms, "lySite", LY_SITE_PROBE, "[false,0]")?;
                probe_until(view_of(a, Svc::Ytm), a, c, ms, "lySiteY", LY_SITE_PROBE, "[false,0]")
            },
        },
        Step {
            name: "the lyrics panel opens beside the page and takes the queue's place; Spotify's timed lines show",
            timeout_ms: 5_000,
            action: |a, t, _| {
                a.handle(FrameCmd::QueuePanel(true), false, t);
                a.handle(FrameCmd::LyricsPanel(true), false, t);
            },
            check: |a, c, ms| {
                let size = a.window.inner_size();
                let scale = a.window.scale_factor();
                let want = views::rect(with_queue(main_layout(size.width, size.height, scale), scale).content);
                let got = view_of(a, Svc::Spotify).bounds().map(|b| format!("{b:?}")).unwrap_or_default();
                ok_if(a.lyrics.open && !a.queue.open && got == format!("{want:?}"), || format!("lyrics={} queue={} {got}", a.lyrics.open, a.queue.open))?;
                ok_if(a.lyrics.status() == LyStatus::Ready && a.lyrics.counts() == (12, true), || format!("{:?} {:?}", a.lyrics.status(), a.lyrics.counts()))?;
                // Shown: 11 lines and a gap, lines are buttons (they jump), credit under them.
                probe_until(&a.frame, a, c, ms, "ly", LY_PROBE, "[true,false,\"Fixture One\",12,11,true,\"Stand-in lyrics, written for Duetport\"]")
            },
        },
        Step {
            name: "the line being sung is lit, in time with the song",
            timeout_ms: 9_000,
            action: |a, _, c| {
                c.scripts.remove("lyLag");
                eval_into(&a.frame, a, "lyLagGo", LY_LAG_START);
                a.push_state();
            },
            check: |a, c, ms| {
                // The worst distance between the lit line and where the song is, over 5 s.
                ok_if(ms >= 6_500, || "measuring".into())?;
                let got = c.scripts.get("lyLag").cloned().unwrap_or_default();
                if got.is_empty() || ms % 1000 < 200 {
                    eval_into(&a.frame, a, "lyLag", "window.__lyLag ? [window.__lyLag.changes >= 2, window.__lyLag.wrong] : 'none'");
                }
                ok_if(got == "[true,0]", || format!("[2 or more changes, looks more than 150 ms off] = {got}"))
            },
        },
        Step {
            name: "clicking a line moves the song there",
            timeout_ms: 4_000,
            action: |a, _, _| {
                let _ = a.frame.evaluate_script("document.querySelectorAll('#ly-lines button')[9].click()");
            },
            check: |a, _, _| {
                // Line 10 starts at 19 s.
                let pos = a.player.position_now(Svc::Spotify, a.now_ms()).unwrap_or(0.0);
                ok_if(playing(a, Svc::Spotify) && (19.0..22.0).contains(&pos), || format!("at {pos:.1} s"))
            },
        },
        Step {
            name: "scrolling by hand stops the following; Follow brings it back",
            timeout_ms: 4_000,
            action: |a, _, _| eval_into(&a.frame, a, "lyScroll", LY_SCROLL_PROBE),
            check: |_, c, _| {
                let got = c.scripts.get("lyScroll").cloned().unwrap_or_default();
                ok_if(got == "[false,true,false]", || format!("Follow shown before, after a wheel, after the click = {got}"))
            },
        },
        Step {
            name: "the next song's lyrics come with the next song",
            timeout_ms: 5_000,
            action: |a, _, _| a.page_cmd(Svc::Spotify, "next", None),
            check: |a, c, ms| {
                ok_if(title(a, Svc::Spotify) == "Fixture Two" && a.lyrics.status() == LyStatus::Ready, || format!("{} {:?}", both(a), a.lyrics.status()))?;
                probe_until(&a.frame, a, c, ms, "lyLast", LY_LAST_PROBE, "[\"Fixture Two\",\"This was Fixture Two\"]")
            },
        },
        Step {
            name: "a line clicked with the page's own lyrics closed moves there too",
            timeout_ms: 6_000,
            action: |a, _, _| {
                let _ = view_of(a, Svc::Spotify).evaluate_script("if(window.__fixture.lyrics().open)document.querySelector('[data-testid=lyrics-button]').click()");
                let _ = a.frame.evaluate_script("document.querySelectorAll('#ly-lines button')[7].click()");
            },
            check: |a, _, ms| {
                // Line 8 starts at 15 s.
                let pos = a.player.position_now(Svc::Spotify, a.now_ms()).unwrap_or(0.0);
                ok_if(ms >= 2_500 && playing(a, Svc::Spotify) && (17.0..21.0).contains(&pos), || format!("at {pos:.1} s"))
            },
        },
        Step {
            name: "a song without lyrics says so",
            timeout_ms: 5_000,
            action: |a, _, c| {
                c.scripts.remove("lyMsg");
                a.page_cmd(Svc::Spotify, "next", None);
            },
            check: |a, c, ms| {
                ok_if(title(a, Svc::Spotify) == "Fixture Three" && a.lyrics.status() == LyStatus::None, || format!("{} {:?}", both(a), a.lyrics.status()))?;
                probe_until(&a.frame, a, c, ms, "lyMsg", LY_MSG_PROBE, "[false,\"Spotify has no lyrics for this song.\",false]")
            },
        },
        Step {
            name: "signed out of Spotify: the panel says to sign in",
            timeout_ms: 5_000,
            action: |a, _, c| {
                c.scripts.remove("lyMsg");
                let _ = view_of(a, Svc::Spotify).evaluate_script("window.__fixture.signOut(true)");
                a.page_cmd(Svc::Spotify, "next", None);
            },
            check: |a, c, ms| {
                ok_if(a.lyrics.status() == LyStatus::SignIn, || format!("{:?}", a.lyrics.status()))?;
                probe_until(&a.frame, a, c, ms, "lyMsg", LY_MSG_PROBE, "[false,\"Spotify shows lyrics only when you are signed in.\",true]")
            },
        },
        Step {
            name: "hand-off: YouTube Music's plain lyrics show, with no made-up timing, and Spotify's close",
            timeout_ms: 9_000,
            action: |a, t, c| {
                let _ = view_of(a, Svc::Spotify).evaluate_script("window.__fixture.signOut(false)");
                c.scripts.remove("ly");
                c.scripts.remove("lySite");
                a.handle(FrameCmd::Replay { svc: Svc::Ytm, link: "watch?v=fixture01".into() }, false, t);
            },
            check: |a, c, ms| {
                ok_if(title(a, Svc::Ytm) == "Fixture One" && a.lyrics.status() == LyStatus::Ready && a.lyrics.counts() == (11, false), || format!("{} {:?} {:?}", both(a), a.lyrics.status(), a.lyrics.counts()))?;
                probe_until(&a.frame, a, c, ms, "ly", LY_PROBE, "[true,false,\"Fixture One\",11,0,false,\"Stand-in lyrics, written for Duetport\"]")?;
                probe_until(view_of(a, Svc::Spotify), a, c, ms, "lySite", "window.__fixture.lyrics().open", "false")
            },
        },
        Step {
            name: "a YouTube Music song without lyrics never shows the last song's words",
            timeout_ms: 9_000,
            action: |a, t, c| {
                // Every look at the panel while the song changes: words may show only under their own song.
                let _ = a.frame.evaluate_script(LY_STALE_START);
                c.scripts.remove("lyStale");
                a.handle(FrameCmd::Replay { svc: Svc::Ytm, link: "watch?v=fixture03".into() }, false, t);
            },
            check: |a, c, ms| {
                ok_if(title(a, Svc::Ytm) == "Fixture Three" && a.lyrics.status() == LyStatus::None && ms >= 4_000, || format!("{} {:?}", both(a), a.lyrics.status()))?;
                probe_until(&a.frame, a, c, ms, "lyStale", "[window.__lyStale.looks > 10, window.__lyStale.wrong]", "[true,0]")
            },
        },
        Step {
            name: "Spotify takes over with the panel open; YouTube Music's own lyrics hold an older song's words",
            timeout_ms: 12_000,
            action: |a, t, c| {
                a.handle(FrameCmd::Replay { svc: Svc::Spotify, link: "/track/fixture01".into() }, false, t);
                c.scripts.remove("lyWords");
                c.scripts.remove("lyAgain");
            },
            check: |a, c, ms| {
                ok_if(ms > 1_500 && playing(a, Svc::Spotify) && a.lyrics.status() == LyStatus::Ready, || both(a))?;
                // Pressing the site's Lyrics button at the wrong moment starts its song over.
                probe_until(view_of(a, Svc::Spotify), a, c, ms, "lyAgain", "window.__fixture.lyrics().restarts", "0")?;
                // Left open in the page by hand, some time after Duetport closed them there. The
                // song there has no lyrics, so the words are an older song's.
                ok_if(ms > 7_500, || "waiting".into())?;
                const OPEN: &str = "(function(){if(!window.__fixture.lyrics().open){window.__fixture.leftOpen('An older song')}return document.querySelector('ytmusic-description-shelf-renderer .description').textContent.indexOf('This was An older song')>=0})()";
                probe_until(view_of(a, Svc::Ytm), a, c, ms, "lyWords", OPEN, "true")
            },
        },
        Step {
            name: "a song opened by hand in Spotify's page: its lyrics show, and it is not started over",
            timeout_ms: 9_000,
            action: |a, _, c| {
                c.scripts.remove("lyAgain");
                c.scripts.remove("lySite");
                let _ = view_of(a, Svc::Spotify).evaluate_script("history.pushState({},'','/track/fixture02');dispatchEvent(new PopStateEvent('popstate',{state:{}}))");
            },
            check: |a, c, ms| {
                ok_if(title(a, Svc::Spotify) == "Fixture Two" && a.lyrics.status() == LyStatus::Ready && ms > 3_500, || format!("{} {:?}", both(a), a.lyrics.status()))?;
                probe_until(view_of(a, Svc::Spotify), a, c, ms, "lySite", "[window.__fixture.lyrics().open, location.pathname]", "[true,\"/track/fixture02\"]")?;
                probe_until(view_of(a, Svc::Spotify), a, c, ms, "lyAgain", "window.__fixture.lyrics().restarts", "0")
            },
        },
        Step {
            name: "the older song's words are not taken for the next one's",
            timeout_ms: 9_000,
            action: |a, t, c| {
                c.scripts.remove("lyStale");
                c.scripts.remove("lyLast");
                a.handle(FrameCmd::Replay { svc: Svc::Ytm, link: "watch?v=fixture01".into() }, false, t);
            },
            check: |a, c, ms| {
                ok_if(title(a, Svc::Ytm) == "Fixture One" && a.lyrics.status() == LyStatus::Ready, || format!("{} {:?}", both(a), a.lyrics.status()))?;
                probe_until(&a.frame, a, c, ms, "lyLast", LY_LAST_PROBE, "[\"Fixture One\",\"This was Fixture One\"]")?;
                probe_until(&a.frame, a, c, ms, "lyStale", "[window.__lyStale.looks > 10, window.__lyStale.wrong]", "[true,0]")
            },
        },
        Step {
            name: "the song after it shows its own lyrics",
            timeout_ms: 6_000,
            action: |a, t, c| {
                // Lyrics opened in the page by hand are not Duetport's to close: closed by hand here.
                let _ = view_of(a, Svc::Ytm).evaluate_script("document.querySelector('tp-yt-paper-tab').click()");
                c.scripts.remove("lyLast");
                c.scripts.remove("lyStale");
                a.handle(FrameCmd::Replay { svc: Svc::Ytm, link: "watch?v=fixture02".into() }, false, t);
            },
            check: |a, c, ms| {
                ok_if(title(a, Svc::Ytm) == "Fixture Two" && a.lyrics.status() == LyStatus::Ready, || format!("{} {:?}", both(a), a.lyrics.status()))?;
                probe_until(&a.frame, a, c, ms, "lyLast", LY_LAST_PROBE, "[\"Fixture Two\",\"This was Fixture Two\"]")?;
                probe_until(&a.frame, a, c, ms, "lyStale", "[window.__lyStale.looks > 10, window.__lyStale.wrong]", "[true,0]")
            },
        },
        Step {
            name: "during an ad the panel says so; the lyrics come back after it",
            timeout_ms: 9_000,
            action: |a, _, c| {
                c.scripts.remove("lyMsg");
                c.scripts.remove("lyLast");
                fixture_ad(a, Svc::Ytm, 4);
            },
            check: |a, c, ms| {
                let saw = c.scripts.get("lyMsg").is_some_and(|m| m.contains("An ad is playing"));
                if a.lyrics.status() == LyStatus::Ad && !saw {
                    eval_into(&a.frame, a, "lyMsg", LY_MSG_PROBE);
                }
                ok_if(saw && a.lyrics.status() == LyStatus::Ready, || format!("ad message seen: {saw}, {:?}", a.lyrics.status()))?;
                probe_until(&a.frame, a, c, ms, "lyLast", LY_LAST_PROBE, "[\"Fixture Two\",\"This was Fixture Two\"]")
            },
        },
        Step {
            name: "in a narrow window the lyrics cover the page",
            timeout_ms: 4_000,
            action: |a, _, _| a.window.set_inner_size(tao::dpi::LogicalSize::new(800.0, 640.0)),
            check: |a, _, _| ok_if(!a.queue_beside() && visible(a) == HIDDEN, || format!("beside={} {:?}", a.queue_beside(), visible(a))),
        },
        Step {
            name: "opening the queue closes the lyrics, the words are forgotten, and the page's own lyrics close again",
            timeout_ms: 5_000,
            action: |a, t, c| {
                a.window.set_inner_size(tao::dpi::LogicalSize::new(1280.0, 820.0));
                c.scripts.remove("lySiteY");
                c.scripts.remove("ly");
                a.handle(FrameCmd::QueuePanel(true), false, t);
            },
            check: |a, c, ms| {
                ok_if(a.queue.open && !a.lyrics.open && a.lyrics.counts().0 == 0, || format!("queue={} lyrics={} {:?}", a.queue.open, a.lyrics.open, a.lyrics.counts()))?;
                probe_until(view_of(a, Svc::Ytm), a, c, ms, "lySiteY", "window.__fixture.lyrics().open", "false")?;
                probe_until(&a.frame, a, c, ms, "ly", "[document.getElementById('lyrics').hidden, document.getElementById('queue').hidden]", "[true,false]")
            },
        },
        Step {
            name: "the lyrics open again",
            timeout_ms: 5_000,
            action: |a, t, _| a.handle(FrameCmd::LyricsPanel(true), false, t),
            check: |a, _, _| ok_if(a.lyrics.status() == LyStatus::Ready, || format!("{} {:?}", both(a), a.lyrics.status())),
        },
        Step {
            name: "a song without any starts",
            timeout_ms: 6_000,
            action: |a, _, _| a.page_cmd(Svc::Ytm, "next", None),
            check: |a, _, _| ok_if(title(a, Svc::Ytm) == "Fixture Three" && a.lyrics.status() == LyStatus::None, || format!("{} {:?}", both(a), a.lyrics.status())),
        },
        Step {
            name: "closing the lyrics closes the page's own, also when the song has none",
            timeout_ms: 6_000,
            action: |a, t, c| {
                c.scripts.remove("lySiteY");
                a.handle(FrameCmd::LyricsPanel(false), false, t);
            },
            check: |a, c, ms| probe_until(view_of(a, Svc::Ytm), a, c, ms, "lySiteY", "window.__fixture.lyrics().open", "false"),
        },
        // ---- song pop-ups -----------------------------------------------------------------------
        Step {
            name: "song pop-ups on: none while the mini player is open",
            timeout_ms: 6_000,
            action: |a, t, c| {
                a.set_setting("songPopup", true);
                a.open_mini(t);
                c.stash.insert("asked", a.toaster.asked().to_string());
                a.page_cmd(Svc::Ytm, "next", None);
            },
            check: |a, c, ms| {
                let before = c.stash.get("asked").cloned().unwrap_or_default();
                ok_if(playing(a, Svc::Ytm) && a.toaster.asked().to_string() == before, || format!("{} asked {before} -> {}", both(a), a.toaster.asked()))?;
                ok_if(ms >= 3_500, || "still watching".into())
            },
        },
        Step {
            name: "with Duetport in the tray, the next song gets one pop-up",
            timeout_ms: 8_000,
            action: |a, _, c| {
                a.close_mini();
                a.hide_to_tray();
                c.stash.insert("asked", a.toaster.asked().to_string());
                a.page_cmd(Svc::Ytm, "next", None);
            },
            check: |a, c, ms| {
                let before: u64 = c.stash.get("asked").and_then(|s| s.parse().ok()).unwrap_or(u64::MAX);
                ok_if(a.toaster.asked() == before.saturating_add(1) && ms >= 3_500, || format!("asked {before} -> {} after {ms} ms", a.toaster.asked()))
            },
        },
        Step {
            name: "song pop-ups off again; the window is back",
            timeout_ms: 3_000,
            action: |a, _, _| {
                a.show_main();
                a.set_setting("songPopup", false);
            },
            check: |a, _, _| ok_if(winutil::is_visible(a.window.hwnd()) && !a.settings.song_popup, || "not back".into()),
        },
        Step {
            name: "a service page that cannot be reached says so (not \"Loading\") and its view is hidden",
            timeout_ms: 10_000,
            action: |a, _, _| {
                a.show(Svc::Ytm);
                // Nothing listens on port 9 here: the connection is refused at once.
                let _ = view_of(a, Svc::Ytm).evaluate_script("location.href = 'http://127.0.0.1:9/'");
            },
            check: |a, c, ms| {
                let s = a.player.get(Svc::Ytm);
                ok_if(s.load_failed && !s.loaded && views::is_visible(view_of(a, Svc::Ytm)) == Some(false), || format!("failed={} loaded={}", s.load_failed, s.loaded))?;
                probe_until(&a.frame, a, c, ms, "failed", FAILED_PROBE, r#"["Couldn't load YouTube Music. Check your connection.",false]"#)
            },
        },
        Step {
            name: "Try again loads it again and shows it",
            timeout_ms: 10_000,
            action: |a, t, _| a.handle(FrameCmd::Home(Svc::Ytm), false, t),
            check: |a, _, _| {
                let s = a.player.get(Svc::Ytm);
                ok_if(s.loaded && !s.load_failed && views::is_visible(view_of(a, Svc::Ytm)) == Some(true), || {
                    format!("failed={} loaded={} visible={:?} shown={:?} search={} settings={}", s.load_failed, s.loaded, views::is_visible(view_of(a, Svc::Ytm)), a.player.shown, a.search.open, a.settings_open)
                })
            },
        },
    ]
}

/// SoundCloud's heart out of the three: [hearts showing, the main heart's service, the others in
/// order, how far they are open (opacity in percent), they can be clicked, main heart's tooltip].
const HEART_PROBE: &str = "(function(){var h=document.getElementById('hearts'),m=h.querySelector('.more'),s=getComputedStyle(m),o=h.firstElementChild;\
return [!h.hidden,o.dataset.svc,Array.prototype.filter.call(m.children,function(b){return !b.hidden}).map(function(b){return b.dataset.svc}).join(),Math.round(s.opacity*100),s.pointerEvents!=='none',o.title]})()";
/// The middle of the main heart, in the view's own pixels.
const HEART_AT: &str = "(function(){var r=document.getElementById('hearts').firstElementChild.getBoundingClientRect();return [r.left+r.width/2,r.top+r.height/2]})()";
/// Pieces on show per service, in the rail, on Home, in the dock and in Settings, and the box's hint.
const PIECES_PROBE: &str = "(function(){var n=function(q){return Array.prototype.filter.call(document.querySelectorAll(q),function(e){return !e.hidden}).length};\
return [n('.svc'),n('.deck'),n('.vol'),n('.col'),n('[data-home]'),document.getElementById('q').placeholder]})()";
/// The open hearts sit left of the main one, clear of the player's controls: [left of it, clear].
const HEART_SIDE_PROBE: &str = "(function(){var h=document.getElementById('hearts'),m=h.querySelector('.more').getBoundingClientRect(),o=h.firstElementChild.getBoundingClientRect(),t=document.querySelector('.transport').getBoundingClientRect();\
return [m.width>0&&m.right<=o.left+1,m.right<=t.left]})()";
/// The dock's sound: [one speaker shown, the center closed, its rows, the center inside the dock, aria-expanded].
const VOL_CENTER_PROBE: &str = "(function(){var b=document.getElementById('vol-btn'),c=document.getElementById('vol-center'),d=document.getElementById('dock').getBoundingClientRect(),r=c.getBoundingClientRect();\
var rows=Array.prototype.filter.call(c.querySelectorAll('.vol'),function(e){return !e.hidden}).map(function(e){return e.dataset.svc}).join();\
return [b.getBoundingClientRect().width>0,c.hidden,rows,c.hidden||(r.width>0&&r.top>=d.top&&r.bottom<=d.bottom&&r.left>=d.left&&r.right<=d.right),b.getAttribute('aria-expanded')]})()";
/// The sleep timer's choices: open or not, how many, inside the dock (where no page covers them),
/// none cut off, and the button's aria-expanded.
const SLEEP_MENU_PROBE: &str = "(function(){var m=document.getElementById('sleep-menu'),d=document.getElementById('dock').getBoundingClientRect(),r=m.getBoundingClientRect();\
var bs=m.querySelectorAll('button'),fit=Array.prototype.every.call(bs,function(b){return b.scrollWidth<=b.clientWidth});\
return [m.hidden,bs.length,m.hidden||(r.top>=d.top&&r.bottom<=d.bottom&&r.left>=d.left&&r.right<=d.right),fit,document.getElementById('sleep-btn').getAttribute('aria-expanded')]})()";
/// Each service's name in the rail fits its button: neither cut nor spilling over.
const RAIL_PROBE: &str = "(function(){return Array.prototype.filter.call(document.querySelectorAll('#side .svc'),function(b){return !b.hidden}).map(function(b){var n=b.querySelector('.name'),r=b.getBoundingClientRect(),q=n.getBoundingClientRect();\
return q.width>0&&n.scrollWidth<=n.clientWidth&&q.left>=r.left&&q.right<=r.right}).join()})()";
/// Home's stats from made-up plays: an artist, an album by an artist, a song by an artist.
const STATS_DATA: &str = "{history:true,plays:3,recent:[],picks:{},stats:{week:S,all:S}}";
const STATS_LOAD: &str = "(function(){var S={secs:200,plays:3,ytm:200,spotify:0,soundcloud:0,artists:[{name:'Chris_Brown',secs:120}],albums:[{title:'Indigo',artist:'Chris Brown',secs:90,art:null}],songs:[{svc:'ytm',title:'Song A',artist:'Band',plays:2,link:'watch?v=abcdefghijk'}]};window.dp.home(DATA);return 1})()";
/// [buttons per list (artists, albums, songs), the song's tooltip].
const STATS_PROBE: &str = "(function(){var n=function(id){return document.querySelectorAll('#'+id+' button').length};return [n('st-artists'),n('st-albums'),n('st-songs'),document.querySelector('#st-songs button').title]})()";
/// [the search box, the kind of result shown].
const LOOKUP_PROBE: &str = "(function(){return [document.getElementById('q').value,document.querySelector('.chips [aria-checked=true]').dataset.filter]})()";
/// Where the result columns start: how many different left edges.
const COLS_PROBE: &str = "(function(){var s={};document.querySelectorAll('.col:not([hidden])').forEach(function(c){s[Math.round(c.getBoundingClientRect().left)]=1});return Object.keys(s).length})()";
const CLOUD_PROBE: &str = "(function(){var s=window.__fixture.state();return [s.now,s.page,s.plays]})()";
const CLOUD_LIKES_PROBE: &str = "(function(){var s=window.__fixture.state();return [s.liked.indexOf(s.now)>=0,s.unlikes]})()";

/// Moves a pointer inside one of our own views, through the browser's test interface: real
/// hovering for the page, while the user's mouse stays where it is.
fn point_at(view: &wry::WebView, x: f64, y: f64) {
    use webview2_com::CallDevToolsProtocolMethodCompletedHandler as Done;
    use wry::WebViewExtWindows;
    let params = windows::core::HSTRING::from(json!({ "type": "mouseMoved", "x": x, "y": y }).to_string());
    if let Ok(core) = unsafe { view.controller().CoreWebView2() } {
        let _ = unsafe { core.CallDevToolsProtocolMethod(windows::core::w!("Input.dispatchMouseEvent"), &params, &Done::create(Box::new(|_, _| Ok(())))) };
    }
}

fn point_at_heart(view: &wry::WebView, c: &Ctx) {
    if let Some(p) = c.scripts.get("heartAt").and_then(|v| serde_json::from_str::<Vec<f64>>(v).ok()).filter(|p| p.len() == 2) {
        point_at(view, p[0], p[1]);
    }
}

fn plays_only(a: &App, s: Svc, want: &str) -> Result<(), String> {
    ok_if(playing(a, s) && title(a, s) == want && s.others().all(|o| !playing(a, o)), || format!("{} / soundcloud {} {:?}", both(a), playing(a, Svc::SoundCloud), title(a, Svc::SoundCloud)))
}

/// SoundCloud, the third service: everything the other two are checked for above, and what is
/// new with three (one heart, switching a service off).
fn soundcloud_steps() -> Vec<Step> {
    const SC: Svc = Svc::SoundCloud;
    vec![
        Step {
            name: "SoundCloud: page loaded, restyled, signed in, its own home picks read",
            timeout_ms: 12_000,
            action: |a, t, _| a.handle(FrameCmd::HomePanel(true), false, t),
            check: |a, _, _| {
                let s = a.player.get(SC);
                let picks = pick_titles(a, SC);
                ok_if(s.loaded && s.theme_applied && s.signed_in == Some(true) && picks == ["Cloud mix", "Home set", "Cloud Two", "Test tones"], || {
                    format!("loaded={} theme={} signed_in={:?} picks={picks:?}", s.loaded, s.theme_applied, s.signed_in)
                })
            },
        },
        Step {
            name: "three services in the rail, on Home, in the dock and in Settings",
            timeout_ms: 4_000,
            action: |a, _, _| eval_into(&a.frame, a, "pieces", PIECES_PROBE),
            check: |a, c, ms| probe_until(&a.frame, a, c, ms, "pieces", PIECES_PROBE, "[3,3,3,3,3,\"Search YouTube Music, Spotify and SoundCloud\"]"),
        },
        Step {
            name: "Spotify plays, before SoundCloud does",
            timeout_ms: 8_000,
            action: |a, _, _| a.page_cmd(Svc::Spotify, "play", None),
            check: |a, _, _| ok_if(playing(a, Svc::Spotify), || both(a)),
        },
        Step {
            name: "starting SoundCloud pauses the others; it owns the bar and the media controls",
            timeout_ms: 8_000,
            action: |a, _, _| a.page_cmd(SC, "play", None),
            check: |a, _, _| {
                plays_only(a, SC, "Cloud One")?;
                let snap = a.smtc.as_ref().map(|s| s.snapshot());
                ok_if(a.player.now_playing(a.now_ms()).is_some_and(|n| n.can_seek), || "no jumping yet".into())?;
                ok_if(a.player.owner() == Some(SC) && snap == Some(("playing".into(), "Cloud One".into())), || format!("{:?} {snap:?}", a.player.owner()))
            },
        },
        Step {
            name: "the position bar moves SoundCloud's song to 0:17, though its page takes no seek commands",
            timeout_ms: 5_000,
            action: |a, t, c| {
                c.scripts.remove("seek");
                a.handle(FrameCmd::Seek(17.0), false, t);
            },
            check: |a, c, ms| {
                ok_if(a.player.now_playing(a.now_ms()).is_some_and(|n| n.can_seek), || "not offered".into())?;
                if ms % 400 < 200 {
                    eval_into(view_of(a, SC), a, "seek", SEEK_PROBE);
                }
                let got = c.scripts.get("seek").and_then(|v| v.parse::<f64>().ok());
                ok_if(got.is_some_and(|t| (17.0..21.0).contains(&t)) && playing(a, SC), || format!("page at {got:?} s"))
            },
        },
        Step {
            name: "one heart in the dock, SoundCloud's; the others are tucked away",
            timeout_ms: 5_000,
            action: |a, _, c| {
                c.scripts.remove("heart");
                eval_into(&a.frame, a, "heartAt", HEART_AT);
            },
            check: |a, c, ms| probe_until(&a.frame, a, c, ms, "heart", HEART_PROBE, "[true,\"soundcloud\",\"ytm,spotify\",0,false,\"Like on SoundCloud\"]"),
        },
        Step {
            name: "pointing at the heart slides the other services' hearts out beside it",
            timeout_ms: 5_000,
            action: |a, _, c| {
                point_at_heart(&a.frame, c);
                c.scripts.remove("heart");
            },
            check: |a, c, ms| probe_until(&a.frame, a, c, ms, "heart", HEART_PROBE, "[true,\"soundcloud\",\"ytm,spotify\",100,true,\"Like on SoundCloud\"]"),
        },
        Step {
            name: "they slide back when the pointer leaves",
            timeout_ms: 5_000,
            action: |a, _, c| {
                point_at(&a.frame, 400.0, 20.0);
                c.scripts.remove("heart");
            },
            check: |a, c, ms| probe_until(&a.frame, a, c, ms, "heart", HEART_PROBE, "[true,\"soundcloud\",\"ytm,spotify\",0,false,\"Like on SoundCloud\"]"),
        },
        Step {
            name: "reaching the heart with the keyboard slides them out too",
            timeout_ms: 5_000,
            action: |a, _, c| {
                c.scripts.remove("heart");
                let _ = a.frame.evaluate_script("document.dispatchEvent(new KeyboardEvent('keydown',{key:'Tab'}));document.getElementById('hearts').firstElementChild.focus({focusVisible:true})");
            },
            check: |a, c, ms| probe_until(&a.frame, a, c, ms, "heart", HEART_PROBE, "[true,\"soundcloud\",\"ytm,spotify\",100,true,\"Like on SoundCloud\"]"),
        },
        Step {
            name: "the other hearts open to the left, over the title, never over the player's controls",
            timeout_ms: 4_000,
            action: |a, _, c| {
                c.scripts.remove("heartSide");
                eval_into(&a.frame, a, "heartSide", HEART_SIDE_PROBE);
            },
            check: |a, c, ms| probe_until(&a.frame, a, c, ms, "heartSide", HEART_SIDE_PROBE, "[true,true]"),
        },
        Step {
            name: "one speaker in the dock; the volume center is closed",
            timeout_ms: 4_000,
            action: |a, _, c| {
                let _ = a.frame.evaluate_script("document.activeElement.blur()");
                c.scripts.remove("volc");
                eval_into(&a.frame, a, "volc", VOL_CENTER_PROBE);
            },
            check: |a, c, ms| probe_until(&a.frame, a, c, ms, "volc", VOL_CENTER_PROBE, "[true,true,\"ytm,spotify,soundcloud\",true,\"false\"]"),
        },
        Step {
            name: "the speaker opens the volume center: a row per service, inside the dock",
            timeout_ms: 4_000,
            action: |a, _, c| {
                c.scripts.remove("volc");
                let _ = a.frame.evaluate_script("document.getElementById('vol-btn').click()");
            },
            check: |a, c, ms| probe_until(&a.frame, a, c, ms, "volc", VOL_CENTER_PROBE, "[true,false,\"ytm,spotify,soundcloud\",true,\"true\"]"),
        },
        Step {
            name: "Escape closes the volume center",
            timeout_ms: 4_000,
            action: |a, _, c| {
                c.scripts.remove("volc");
                let _ = a.frame.evaluate_script("document.getElementById('vol-center').dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true}))");
            },
            check: |a, c, ms| probe_until(&a.frame, a, c, ms, "volc", VOL_CENTER_PROBE, "[true,true,\"ytm,spotify,soundcloud\",true,\"false\"]"),
        },
        Step {
            name: "the sleep timer's choices open inside the dock, where a shown page cannot cover them",
            timeout_ms: 4_000,
            action: |a, _, c| {
                c.scripts.remove("sleepm");
                let _ = a.frame.evaluate_script("document.getElementById('sleep-btn').click()");
            },
            check: |a, c, ms| probe_until(&a.frame, a, c, ms, "sleepm", SLEEP_MENU_PROBE, "[false,6,true,true,\"true\"]"),
        },
        Step {
            name: "Escape closes the sleep timer's choices",
            timeout_ms: 4_000,
            action: |a, _, c| {
                c.scripts.remove("sleepm");
                let _ = a.frame.evaluate_script("document.getElementById('sleep-menu').dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true}))");
            },
            check: |a, c, ms| probe_until(&a.frame, a, c, ms, "sleepm", SLEEP_MENU_PROBE, "[true,6,true,true,\"false\"]"),
        },
        Step {
            name: "every service's name fits its button in the rail",
            timeout_ms: 4_000,
            action: |a, _, c| {
                c.scripts.remove("rail");
                eval_into(&a.frame, a, "rail", RAIL_PROBE);
            },
            check: |a, c, ms| probe_until(&a.frame, a, c, ms, "rail", RAIL_PROBE, "\"true,true,true\""),
        },
        Step {
            name: "Home's top artists, albums and songs are buttons; a song plays again",
            timeout_ms: 4_000,
            action: |a, t, c| {
                a.handle(FrameCmd::HomePanel(true), false, t);
                c.scripts.remove("stats");
                let _ = a.frame.evaluate_script(&STATS_LOAD.replace("DATA", STATS_DATA));
            },
            check: |a, c, ms| probe_until(&a.frame, a, c, ms, "stats", STATS_PROBE, "[1,2,2,\"Play \\\"Song A\\\" in YouTube Music\"]"),
        },
        Step {
            name: "an artist there is looked up in every service, showing artists",
            timeout_ms: 5_000,
            action: |a, _, c| {
                c.scripts.remove("lookup");
                let _ = a.frame.evaluate_script("document.querySelector('#st-artists button').click()");
            },
            check: |a, c, ms| {
                probe_until(&a.frame, a, c, ms, "lookup", LOOKUP_PROBE, "[\"Chris Brown\",\"artists\"]")?;
                ok_if(a.search.open && a.search.query() == "Chris Brown", || format!("open={} q={:?}", a.search.open, a.search.query()))
            },
        },
        Step {
            name: "an album there is looked up with its artist, showing albums",
            timeout_ms: 5_000,
            action: |a, t, c| {
                c.scripts.remove("lookup");
                c.scripts.remove("stats");
                // Back to Home's stats first: the search replaced them.
                let _ = a.frame.evaluate_script("document.getElementById('q').value='';document.getElementById('q').dispatchEvent(new Event('input',{bubbles:true}))");
                a.handle(FrameCmd::HomePanel(true), false, t);
                let _ = a.frame.evaluate_script(&format!("{};document.querySelector('#st-albums button').click()", STATS_LOAD.replace("DATA", STATS_DATA)));
            },
            check: |a, c, ms| {
                probe_until(&a.frame, a, c, ms, "lookup", LOOKUP_PROBE, "[\"Indigo Chris Brown\",\"albums\"]")?;
                ok_if(a.search.query() == "Indigo Chris Brown", || format!("q={:?}", a.search.query()))
            },
        },
        Step {
            name: "Home shows the real stats again, once every service has answered those searches",
            timeout_ms: 15_000,
            action: |a, _, c| {
                c.scripts.remove("lookup");
                let _ = a.frame.evaluate_script("document.getElementById('q').value='';document.getElementById('q').dispatchEvent(new Event('input',{bubbles:true}));document.getElementById('st-albums').textContent=''");
                a.push_home();
                c.scripts.remove("stats");
            },
            check: |a, c, ms| {
                // A late answer would otherwise land in the next steps' searches.
                ok_if(Svc::ALL.iter().all(|&s| a.search.status(s) == &Status::Done && a.search.hits_query(s) == a.search.query()), || sides(a))?;
                probe_until(&a.frame, a, c, ms, "stats", "document.getElementById('st-albums').textContent.indexOf('Indigo')", "-1")
            },
        },
        Step {
            name: "the heart presses SoundCloud's own like button",
            timeout_ms: 6_000,
            action: |a, t, _| {
                let _ = a.frame.evaluate_script("document.activeElement.blur()");
                a.handle(FrameCmd::Seek(3.0), false, t); // far from its end: the next step is about this same song
                a.handle(FrameCmd::Like { svc: SC, q: None }, false, t);
                eval_into(view_of(a, SC), a, "scLikes", CLOUD_LIKES_PROBE);
            },
            check: |a, c, ms| {
                let liked = a.player.now_playing(0).and_then(|n| n.liked);
                ok_if(liked == Some(true), || format!("liked {liked:?}"))?;
                probe_until(view_of(a, SC), a, c, ms, "scLikes", CLOUD_LIKES_PROBE, "[true,0]")
            },
        },
        Step {
            name: "pressing it again does not undo the like (SoundCloud's button would)",
            timeout_ms: 5_000,
            action: |a, t, c| {
                a.handle(FrameCmd::Like { svc: SC, q: None }, false, t);
                c.scripts.remove("scLikes");
            },
            check: |a, c, ms| {
                ok_if(ms >= 1_500, || "waiting".into())?;
                probe_until(view_of(a, SC), a, c, ms, "scLikes", CLOUD_LIKES_PROBE, "[true,0]")
            },
        },
        Step {
            name: "a SoundCloud ad, with ad-mute on, is muted; the position bar is off",
            timeout_ms: 5_000,
            action: |a, t, c| {
                a.set_setting("adMute", true);
                c.stash.insert("adSong", title(a, SC));
                // From its start: the stand-in's songs last 30 s, and this one must outlast the ad.
                a.handle(FrameCmd::Seek(1.0), false, t);
                fixture_ad(a, SC, 4);
            },
            check: |a, _, _| {
                let np = a.player.now_playing(a.now_ms());
                ok_if(a.player.in_ad(SC) && muted(a, SC) && !muted(a, Svc::Spotify) && np.is_some_and(|n| n.in_ad && !n.can_seek), || format!("in_ad={} muted={}", a.player.in_ad(SC), muted(a, SC)))
            },
        },
        Step {
            name: "after its ad the song goes on, with sound",
            timeout_ms: 9_000,
            action: nothing,
            check: |a, c, _| {
                let song = c.stash.get("adSong").cloned().unwrap_or_default();
                ok_if(!song.is_empty() && !a.player.in_ad(SC) && !muted(a, SC) && playing(a, SC) && title(a, SC) == song, || format!("in_ad={} muted={} playing={} {:?} want {song:?}", a.player.in_ad(SC), muted(a, SC), playing(a, SC), title(a, SC)))
            },
        },
        Step {
            name: "search lists SoundCloud's results in a third column; a Go+ song is marked and has no +",
            timeout_ms: 10_000,
            action: |a, t, c| {
                a.set_setting("adMute", false);
                a.handle(FrameCmd::HomePanel(true), false, t);
                a.handle(FrameCmd::Search("cloud".into()), false, t);
                c.scripts.remove("cols");
            },
            check: |a, c, ms| {
                let got: Vec<_> = hits(a, SC).iter().map(|h| (h.title.clone(), h.kind.key(), h.link.is_some(), h.subtitle.contains("Go+"))).collect();
                let want = [("cloud artist", "profile", false, false), ("cloud song one", "song", true, false), ("cloud plus song", "song", false, true), ("cloud song two", "song", true, false), ("cloud set", "playlist", false, false)];
                ok_if(got.len() == 5 && got.iter().zip(want).all(|(g, w)| (g.0.as_str(), g.1, g.2, g.3) == w), || format!("{got:?}"))?;
                ok_if(!hits(a, Svc::Ytm).is_empty() && !hits(a, Svc::Spotify).is_empty(), || sides(a))?;
                probe_until(&a.frame, a, c, ms, "cols", COLS_PROBE, "3")
            },
        },
        Step {
            name: "in a narrow window the three columns stack",
            timeout_ms: 5_000,
            action: |a, _, c| {
                c.scripts.remove("cols");
                a.window.set_inner_size(tao::dpi::LogicalSize::new(820.0, 820.0));
            },
            check: |a, c, ms| probe_until(&a.frame, a, c, ms, "cols", COLS_PROBE, "1"),
        },
        Step {
            name: "songs of all three services wait in one queue",
            timeout_ms: 5_000,
            action: |a, t, _| {
                a.window.set_inner_size(tao::dpi::LogicalSize::new(1280.0, 820.0));
                a.handle(FrameCmd::QueueClear, false, t);
                // SoundCloud's settled results: artist, song one, plus song, song two, set.
                queue_hit(a, t, SC, 1);
                queue_hit(a, t, Svc::Ytm, 0);
                queue_hit(a, t, SC, 2); // the Go+ song: refused
                queue_hit(a, t, SC, 3);
                queue_hit(a, t, Svc::Spotify, 0);
            },
            check: |a, _, _| {
                let want = [(SC, "cloud song one"), (Svc::Ytm, "cloud top song"), (SC, "cloud song two"), (Svc::Spotify, "cloud top song")].map(|(s, t)| (s, t.to_string()));
                ok_if(queued(a) == want, || format!("{:?}", queued(a)))
            },
        },
        Step {
            name: "the queue starts with SoundCloud's song",
            timeout_ms: 10_000,
            action: |a, t, _| {
                if let Some(id) = a.queue.items().first().map(|i| i.id) {
                    a.handle(FrameCmd::QueuePlay(id), false, t);
                }
            },
            check: |a, _, _| plays_only(a, SC, "cloud song one"),
        },
        Step {
            name: "hand-off: SoundCloud is held before its end (its pause fades) and YouTube Music plays",
            timeout_ms: 9_000,
            action: |a, _, _| near_end(a, SC),
            check: |a, _, _| {
                plays_only(a, Svc::Ytm, "cloud top song")?;
                ok_if(title(a, SC) == "cloud song one", || format!("SoundCloud went on to {:?}", title(a, SC)))
            },
        },
        Step {
            name: "hand-off back into SoundCloud",
            timeout_ms: 10_000,
            action: |a, _, _| near_end(a, Svc::Ytm),
            check: |a, _, _| plays_only(a, SC, "cloud song two"),
        },
        Step {
            name: "hand-off from a SoundCloud player that empties instead of pausing: Spotify plays",
            timeout_ms: 9_000,
            action: |a, _, _| near_end(a, SC),
            check: |a, _, _| {
                plays_only(a, Svc::Spotify, "cloud top song")?;
                ok_if(title(a, SC) == "cloud song two" && queued(a).is_empty(), || format!("{:?} {:?}", title(a, SC), queued(a)))
            },
        },
        Step {
            name: "SoundCloud's heart on a Spotify song: its matches, one of them liked already",
            timeout_ms: 8_000,
            action: |a, t, _| a.handle(FrameCmd::Like { svc: SC, q: None }, false, t),
            check: |a, _, _| {
                let f = a.likes.finder.as_ref().ok_or("no list")?;
                ok_if(f.status == LikeStatus::Ready && f.matches.len() == 3 && f.matches.iter().filter(|m| m.liked).count() == 1, || format!("{:?} {} matches", f.status, f.matches.len()))
            },
        },
        Step {
            name: "picking one likes it on SoundCloud",
            timeout_ms: 6_000,
            action: |a, t, c| {
                if let Some(f) = a.likes.finder.clone()
                    && let Some(m) = f.matches.iter().rfind(|m| !m.liked)
                {
                    a.handle(FrameCmd::LikePick { id: f.id, idx: m.idx }, false, t);
                }
                c.scripts.remove("scLiked");
            },
            check: |a, c, ms| {
                ok_if(a.likes.saved_for(SC, &playing_key(a)), || format!("{:?}", like_status(a)))?;
                probe_until(view_of(a, SC), a, c, ms, "scLiked", "window.__fixture.state().liked.filter(function(p){return /two$/.test(p)}).length", "1")
            },
        },
        Step {
            name: "the list closes; SoundCloud's page is back where it was",
            timeout_ms: 6_000,
            action: |_, _, c| {
                c.scripts.remove("cloud");
            },
            check: |a, c, ms| {
                ok_if(a.likes.finder.is_none(), || "still open".into())?;
                probe_until(view_of(a, SC), a, c, ms, "cloud", "window.__fixture.state().page", "\"home\"").or_else(|_| ok_if(c.scripts.get("cloud").is_some_and(|p| p == "\"search\""), || format!("{:?}", c.scripts.get("cloud"))))
            },
        },
        Step {
            name: "a SoundCloud song that is not on its page in view plays from its own page, then the page steps back",
            timeout_ms: 12_000,
            action: |a, t, c| {
                let _ = view_of(a, SC).evaluate_script("window.__fixture.go('/fxartist')");
                a.handle(FrameCmd::Replay { svc: SC, link: "/duetport/fixture03".into() }, false, t);
                c.scripts.remove("cloud");
            },
            check: |a, c, ms| {
                plays_only(a, SC, "Cloud Three")?;
                probe_until(view_of(a, SC), a, c, ms, "cloud", "[window.__fixture.state().now,window.__fixture.state().at]", "[\"/duetport/fixture03\",\"/fxartist\"]")
            },
        },
        Step {
            name: "then another: the track page's old Play button is not pressed for it",
            timeout_ms: 12_000,
            action: |a, t, c| {
                eval_into(view_of(a, SC), a, "cloudPlays", "window.__fixture.state().plays");
                a.handle(FrameCmd::Replay { svc: SC, link: "/duetport/fixture02".into() }, false, t);
                c.scripts.remove("cloud");
            },
            check: |a, c, ms| {
                plays_only(a, SC, "Cloud Two")?;
                let before: i64 = c.scripts.get("cloudPlays").and_then(|v| v.parse().ok()).unwrap_or(-9);
                probe_until(view_of(a, SC), a, c, ms, "cloud", CLOUD_PROBE, &format!("[\"/duetport/fixture02\",\"artist\",{}]", before + 1))
            },
        },
        Step {
            name: "that song, moved to 0:14 and paused",
            timeout_ms: 5_000,
            action: |a, t, _| a.handle(FrameCmd::Seek(14.0), false, t),
            check: |a, c, ms| {
                if ms > 600 && playing(a, SC) {
                    a.page_cmd(SC, "pause", None);
                }
                ok_if(!playing(a, SC), || both(a))?;
                probe_until(view_of(a, SC), a, c, ms, "cloud", "window.__fixture.state().t >= 14", "true")
            },
        },
        Step {
            name: "a paused SoundCloud song asked for again plays from its start, though its track page says Pause",
            timeout_ms: 7_000,
            action: |a, t, c| {
                eval_into(view_of(a, SC), a, "cloudPlays", "window.__fixture.state().plays");
                a.handle(FrameCmd::Replay { svc: SC, link: "/duetport/fixture02".into() }, false, t);
                c.scripts.remove("cloud");
            },
            check: |a, c, ms| {
                plays_only(a, SC, "Cloud Two")?;
                probe_until(view_of(a, SC), a, c, ms, "cloud", "(function(){var s=window.__fixture.state();return [s.page,!s.paused&&s.t>0.5&&s.t<7]})()", "[\"artist\",true]")
            },
        },
        Step {
            name: "a SoundCloud song that stops by itself at its start is set going again",
            timeout_ms: 12_000,
            action: |a, t, c| {
                a.handle(FrameCmd::Replay { svc: SC, link: "/duetport/fxstopscloud".into() }, false, t);
                c.scripts.remove("cloud");
            },
            check: |a, c, ms| {
                plays_only(a, SC, "Song fxstopscloud")?;
                probe_until(view_of(a, SC), a, c, ms, "cloud", "(function(){var s=window.__fixture.state();return [s.now,!s.paused&&s.t>1.5]})()", "[\"/duetport/fxstopscloud\",true]")
            },
        },
        Step {
            name: "a SoundCloud song just started, for a pause",
            timeout_ms: 8_000,
            action: |a, t, _| a.handle(FrameCmd::Replay { svc: SC, link: "/duetport/fixture01".into() }, false, t),
            check: |a, _, _| plays_only(a, SC, "Cloud One"),
        },
        Step {
            name: "paused by the user right after its start, it stays paused",
            timeout_ms: 7_000,
            action: |a, t, _| a.handle(FrameCmd::Pause(Some(SC)), false, t),
            check: |a, _, ms| ok_if(ms >= 4_500 && !playing(a, SC), || format!("{ms} ms, {}", both(a))),
        },
        Step {
            name: "a SoundCloud ad, paused",
            timeout_ms: 8_000,
            action: |a, _, c| {
                a.page_cmd(SC, "play", None);
                eval_into(view_of(a, SC), a, "adsDone", "window.__fixture.state().adsDone");
                let _ = view_of(a, SC).evaluate_script("setTimeout(function(){window.__fixture.ad(5)},400)");
                c.scripts.remove("cloud");
            },
            check: |a, c, ms| {
                if ms > 2_000 && playing(a, SC) {
                    a.page_cmd(SC, "pause", None);
                }
                ok_if(ms > 2_000 && !playing(a, SC), || both(a))?;
                probe_until(view_of(a, SC), a, c, ms, "cloud", "(function(){var s=window.__fixture.state();return [s.inAd,s.paused]})()", "[true,true]")
            },
        },
        Step {
            name: "a song asked for while that ad is paused: the ad plays out in full, then the song",
            timeout_ms: 16_000,
            action: |a, t, c| {
                a.handle(FrameCmd::Replay { svc: SC, link: "/duetport/fixture03".into() }, false, t);
                c.scripts.remove("cloud");
            },
            check: |a, c, ms| {
                plays_only(a, SC, "Cloud Three")?;
                let before: i64 = c.scripts.get("adsDone").and_then(|v| v.parse().ok()).unwrap_or(-9);
                probe_until(view_of(a, SC), a, c, ms, "cloud", "(function(){var s=window.__fixture.state();return [s.now,s.inAd,!s.paused,s.adsDone]})()", &format!("[\"/duetport/fixture03\",false,true,{}]", before + 1))
            },
        },
        Step {
            name: "the lyrics panel says SoundCloud has none",
            timeout_ms: 8_000,
            action: |a, t, c| {
                c.scripts.remove("lyMsg");
                a.handle(FrameCmd::LyricsPanel(true), false, t);
            },
            check: |a, c, ms| probe_until(&a.frame, a, c, ms, "lyMsg", LY_MSG_PROBE, "[false,\"SoundCloud does not show lyrics.\",false]"),
        },
        Step {
            name: "Duetport's button on the second song inside a playlist's card adds that one, with the card's artist",
            timeout_ms: 8_000,
            action: |a, t, c| {
                a.handle(FrameCmd::LyricsPanel(false), false, t);
                a.handle(FrameCmd::QueueClear, false, t);
                a.show(SC);
                let _ = view_of(a, SC).evaluate_script("window.__fixture.go('/search?q=card')");
                c.scripts.remove("inSc");
            },
            check: |a, c, ms| {
                if queued(a).is_empty() && ms > 1_200 && ms % 1000 < 200 {
                    eval_into(view_of(a, SC), a, "inSc", &INPAGE_PROBE.replace("ytmusic-responsive-list-item-renderer", ".compactTrackList__item:nth-child(2) a.trackItem__trackTitle, ytmusic-responsive-list-item-renderer"));
                }
                let first = a.queue.items().first().map(|i| (i.title.clone(), i.artist.clone(), i.art.is_some()));
                ok_if(first == Some(("Cloud Two".into(), "Test tones (soundcloud)".into(), true)), || format!("{first:?} {:?}", c.scripts.get("inSc")))
            },
        },
        Step {
            name: "a song asked for while such a card is on the page plays, not the card's first song",
            timeout_ms: 10_000,
            action: |a, t, _| a.handle(FrameCmd::Replay { svc: SC, link: "/duetport/fixture02".into() }, false, t),
            check: |a, _, _| plays_only(a, SC, "Cloud Two"),
        },
        Step {
            name: "Duetport's button on a song row of a SoundCloud playlist adds that song",
            timeout_ms: 8_000,
            action: |a, t, c| {
                a.handle(FrameCmd::LyricsPanel(false), false, t);
                a.handle(FrameCmd::QueueClear, false, t);
                a.show(SC);
                let _ = view_of(a, SC).evaluate_script("window.__fixture.go('/duetport/sets/fxhome')");
                c.scripts.remove("inSc");
            },
            check: |a, c, ms| {
                if queued(a).is_empty() && ms > 800 && ms % 1000 < 200 {
                    eval_into(view_of(a, SC), a, "inSc", &INPAGE_PROBE.replace("ytmusic-responsive-list-item-renderer", "a.trackItem__trackTitle, ytmusic-responsive-list-item-renderer"));
                }
                let first = a.queue.items().first().map(|i| (i.title.clone(), i.artist.clone(), i.art.is_some()));
                ok_if(first == Some(("Cloud One".into(), "Test tones (soundcloud)".into(), true)), || format!("{first:?} {:?}", c.scripts.get("inSc")))
            },
        },
        Step {
            name: "the mini player has one heart too; pointing at it shows the others",
            timeout_ms: 8_000,
            action: |a, t, c| {
                a.open_mini(t);
                c.scripts.remove("heart");
                c.scripts.remove("heartAt");
            },
            check: |a, c, ms| {
                let m = a.mini.as_ref().filter(|m| m.ready).ok_or("not open")?;
                if !c.scripts.contains_key("heartAt") {
                    eval_into(&m.view, a, "heartAt", HEART_AT);
                } else if ms % 500 < 200 {
                    point_at_heart(&m.view, c);
                }
                // The heart's words follow the song playing now: liked earlier in this run, or not.
                let words = if a.player.get(SC).liked == Some(true) { "In your liked songs on" } else { "Like on" };
                probe_until(&m.view, a, c, ms, "heart", HEART_PROBE, &format!("[true,\"soundcloud\",\"ytm,spotify\",100,true,\"{words} SoundCloud\"]"))
            },
        },
        Step {
            name: "SoundCloud switched off: it stops, its page is unloaded, and it is gone from the window",
            timeout_ms: 6_000,
            action: |a, t, c| {
                a.close_mini();
                c.scripts.remove("pieces");
                a.handle(FrameCmd::Service { svc: SC, on: false }, false, t);
            },
            check: |a, c, ms| {
                ok_if(a.view(SC).is_none() && !playing(a, SC) && a.player.shown != SC, || format!("view {} shown {:?}", a.view(SC).is_some(), a.player.shown))?;
                probe_until(&a.frame, a, c, ms, "pieces", PIECES_PROBE, "[2,2,2,2,2,\"Search YouTube Music and Spotify\"]")
            },
        },
        Step {
            name: "that is saved; its queued song stays listed but is passed over",
            timeout_ms: 8_000,
            action: |a, t, _| {
                a.handle(FrameCmd::HomePanel(true), false, t);
                a.handle(FrameCmd::Search("after".into()), false, t);
            },
            check: |a, _, _| {
                let disk = Settings::load(&a.settings_path).0;
                ok_if(!disk.is_on(SC) && disk.is_on(Svc::Ytm) && disk.is_on(Svc::Spotify), || "not on disk".into())?;
                ok_if(queued(a).len() == 1 && !a.queue.wants_hold(), || format!("{:?} hold={}", queued(a), a.queue.wants_hold()))?;
                ok_if(hits(a, Svc::Spotify).len() == 4 && hits(a, SC).is_empty(), || sides(a))
            },
        },
        Step {
            name: "a YouTube Music song then offers Spotify's heart only",
            timeout_ms: 8_000,
            action: |a, _, c| {
                a.page_cmd(Svc::Ytm, "play", None);
                c.scripts.remove("heart");
            },
            check: |a, c, ms| {
                ok_if(playing(a, Svc::Ytm), || both(a))?;
                let got = c.scripts.get("heart").cloned().unwrap_or_default();
                if !got.starts_with("[true,\"ytm\",\"spotify\",") && ms % 400 < 200 {
                    eval_into(&a.frame, a, "heart", HEART_PROBE);
                }
                ok_if(got.starts_with("[true,\"ytm\",\"spotify\","), || got.clone())
            },
        },
        Step {
            name: "switched on again: it loads and is back in its places",
            timeout_ms: 15_000,
            action: |a, t, c| {
                a.handle(FrameCmd::QueueClear, false, t);
                c.scripts.remove("pieces");
                a.handle(FrameCmd::Service { svc: SC, on: true }, false, t);
            },
            check: |a, c, ms| {
                ok_if(a.view(SC).is_some() && a.player.get(SC).loaded, || "not loaded".into())?;
                probe_until(&a.frame, a, c, ms, "pieces", PIECES_PROBE, "[3,3,3,3,3,\"Search YouTube Music, Spotify and SoundCloud\"]")
            },
        },
        Step {
            name: "and plays again",
            timeout_ms: 8_000,
            action: |a, t, _| {
                a.handle(FrameCmd::HomePanel(false), false, t);
                a.page_cmd(SC, "play", None);
            },
            check: |a, _, _| plays_only(a, SC, "Cloud One"),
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
        // The last two take YouTube Music's page away for a moment: they stay last.
        let mut all = steps();
        let last = all.split_off(all.len() - 2);
        all.extend(soundcloud_steps());
        all.extend(last);
        SelfTest { report, data, steps: all, idx: 0, started: None, total: Instant::now(), ctx: Ctx::default(), results: Vec::new() }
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
