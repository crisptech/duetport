//! The service's own Skip button in Duetport's dock or mini player.
//!
//! YouTube takes a skip only from a real press on its own button. While an ad can be skipped and
//! its page is not on screen, that page's view is brought up in the dock, cut down to exactly that
//! button: what the user sees and presses there is the site's own button, so one press skips.
//! Nothing is pressed for the user, and the page is told to ignore every press that is not on it.
//! The button takes on the look of Skip ad in the player first, out of sight: sites draw theirs
//! half see-through over the video, which looks broken when cut out.
//!
//! With that page on screen its view stays where it is until the pointer comes to Skip ad in the
//! player (a "reach"). Then the button is brought there in the same way, and a still picture stands
//! in for the page until the ad is over or the pointer has left.

use crate::{UserEvent, app::App, log::log, views, winutil};
use duetport_core::{Svc, layout::Rect};
use serde_json::json;
use tao::platform::windows::WindowExtWindows;
use std::{
    cell::{Cell, RefCell},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};
use wry::WebViewExtWindows;

/// How often a reach looks where the pointer is.
const POLL_MS: u64 = 30;
/// The pointer still counts as being at the button this far from it (CSS pixels). A little more
/// than the distance the players call "coming to it", so the button does not come and go.
const NEAR: f64 = 36.0;
/// A page that does not say its button is ready by then shows it as it is.
const READY_MS: u128 = 600;

/// The window whose player shows the button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Dock,
    Mini,
}

impl Place {
    fn key(self) -> &'static str {
        if self == Place::Dock { "dock" } else { "mini" }
    }
}

/// A service's button as it is on show in a player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shown {
    pub svc: Svc,
    pub place: Place,
    /// Where the button is in the service's page, and in the player (physical pixels).
    pub spot: Rect,
    pub at: Rect,
}

#[derive(Default)]
pub struct SkipSlot {
    /// Where each page says its Skip button is, while an ad offers one that nothing covers.
    pub spot: duetport_core::svc::PerSvc<Option<Rect>>,
    /// Where each player leaves room for it.
    dock: Option<Rect>,
    mini: Option<Rect>,
    pub shown: std::cell::Cell<Option<Shown>>,
    /// What that button says.
    pub label: duetport_core::svc::PerSvc<String>,
    /// The button on show has its look and is in the player; until then it is out of sight.
    pub ready: Cell<bool>,
    /// The player's colors beside the button, from a picture just taken.
    sides: Cell<Option<(u32, u32)>>,
    /// Since when the button has been on its way.
    since: Cell<Option<Instant>>,
    /// The player last told to leave room, and whether it has to say when the pointer comes.
    told: Option<(Place, bool)>,
    /// The page is on screen and the pointer is at Skip ad in a player.
    pub reach: Cell<bool>,
    /// The picture that stands in for the page meanwhile.
    pub still: RefCell<Option<winutil::Still>>,
    /// Looks since the reach was over.
    over: u32,
    /// Keeps the pointer watched, and goes false once nobody has to look any more.
    watch: Option<Arc<AtomicBool>>,
    /// The self-test's pointer: where it is in the player's window. It never uses the real one.
    pub pointer: Cell<Option<Option<(i32, i32)>>>,
}

impl SkipSlot {
    pub fn forget_mini(&mut self) {
        self.mini = None;
    }
}

impl App {
    /// Which player should show the site's own Skip button now, and whose. The last part says that
    /// the page is on screen, so its button only comes while the pointer is there.
    pub fn skip_place(&self) -> Option<(Svc, Place, bool)> {
        let svc = self.player.now_playing(self.now_ms())?.svc;
        self.skip.spot[svc.idx()]?;
        if !self.player.can_skip_ad(svc) || self.likes.finder.as_ref().is_some_and(|f| f.svc == svc) {
            return None;
        }
        let main = self.window.is_visible() && !self.window.is_minimized();
        let page = main && self.on_screen(svc);
        if self.mini.is_some() && !(main && winutil::is_foreground(self.main_hwnd())) {
            return Some((svc, Place::Mini, page));
        }
        main.then_some((svc, Place::Dock, page))
    }

    /// For the players: which one leaves room for the button, and how much (CSS pixels).
    pub fn skip_json(&self) -> serde_json::Value {
        let Some((svc, place, page)) = self.skip_place() else { return serde_json::Value::Null };
        let Some(spot) = self.skip.spot[svc.idx()] else { return serde_json::Value::Null };
        let scale = match (&self.mini, place) {
            (Some(m), Place::Mini) => m.window.scale_factor(),
            _ => self.window.scale_factor(),
        };
        json!({ "in": place.key(), "w": spot.w as f64 / scale, "h": spot.h as f64 / scale, "reach": page, "label": self.skip.label[svc.idx()] })
    }

    /// A player says where its room for the button is.
    pub fn on_skip_room(&mut self, mini: bool, at: Option<Rect>) {
        if mini { self.skip.mini = at } else { self.skip.dock = at }
        self.sync_skip();
    }

    /// The page says where its Skip button is.
    pub fn on_skip_spot(&mut self, svc: Svc, spot: Option<Rect>) {
        self.skip.spot[svc.idx()] = spot;
        self.push_state();
        self.sync_skip();
    }

    /// Puts the button where it belongs now, or the page back.
    pub fn sync_skip(&mut self) {
        let place = self.skip_place();
        let tell = place.map(|p| (p.1, p.2));
        if tell != self.skip.told {
            self.skip.told = tell;
            self.push_state();
        }
        let on_page = place.is_some_and(|p| p.2);
        if on_page && !self.skip.reach.get() && self.at_skip() {
            // The ad became skippable under a waiting pointer.
            return self.on_skip_reach();
        }
        let want = place.filter(|_| !on_page || self.skip.reach.get()).and_then(|(svc, place, _)| {
            let at = if place == Place::Dock { self.skip.dock } else { self.skip.mini }?;
            Some(Shown { svc, place, spot: self.skip.spot[svc.idx()]?, at })
        });
        if want.is_none() || !on_page {
            self.skip.reach.set(false);
        }
        let had = self.skip.shown.get();
        if want == had {
            return;
        }
        if let Some(old) = had
            && want.is_none_or(|w| (w.svc, w.place) != (old.svc, old.place))
        {
            self.take_back_skip();
        }
        if let Some(w) = want {
            self.put_skip(w, had.is_none_or(|h| (h.svc, h.place) != (w.svc, w.place)));
        }
    }

    /// Where Skip ad is in a player, and that player's window.
    pub fn skip_room(&self) -> Option<(isize, Rect)> {
        match self.skip_place()?.1 {
            Place::Dock => Some((self.main_hwnd(), self.skip.dock?)),
            Place::Mini => Some((self.mini.as_ref()?.window.hwnd(), self.skip.mini?)),
        }
    }

    /// The pointer is at Skip ad in a player.
    pub fn at_skip(&self) -> bool {
        let Some((top, r)) = self.skip_room() else { return false };
        let near = (NEAR * self.window.scale_factor()) as i32;
        let r = Rect { x: r.x - near, y: r.y - near, w: r.w + 2 * near as u32, h: r.h + 2 * near as u32 };
        match self.skip.pointer.get().filter(|_| self.fixture) {
            Some(p) => p.is_some_and(|(x, y)| x >= r.x && y >= r.y && x < r.x + r.w as i32 && y < r.y + r.h as i32),
            None => winutil::pointer_in(top, r),
        }
    }

    /// The pointer came to Skip ad while the page is on screen: its button goes there, ready for the
    /// press, and a picture of the page stays where the page was.
    pub fn on_skip_reach(&mut self) {
        if self.skip.reach.get() || !self.skip_place().is_some_and(|p| p.2) || self.skip_room().is_none() || !self.at_skip() {
            return;
        }
        self.skip.since.set(Some(Instant::now()));
        let shot = winutil::Shot::of(self.main_hwnd());
        let still = shot.as_ref().and_then(|s| winutil::Still::of(s, self.main_hwnd(), self.content()));
        if let (Some(s), Some((top, r))) = (&shot, self.skip_room())
            && top == self.main_hwnd()
        {
            self.skip.sides.set(Some(s.sides(r)));
        }
        if still.is_none() {
            log("skip ad: no picture of the page");
        }
        *self.skip.still.borrow_mut() = still;
        self.skip.over = 0;
        self.skip.reach.set(true);
        self.sync_skip();
        if let Some(w) = self.skip.watch.take() {
            w.store(false, Relaxed);
        }
        let on = Arc::new(AtomicBool::new(true));
        self.skip.watch = Some(on.clone());
        let p = self.proxy.clone();
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_millis(POLL_MS));
                if !on.load(Relaxed) || p.send_event(UserEvent::SkipPoll).is_err() {
                    break;
                }
            }
        });
    }

    /// During a reach: has the pointer left? A few looks after it is over, the picture goes too; by
    /// then the page has been drawn in its place again, its button as the site has it.
    pub fn on_skip_poll(&mut self) {
        self.skip_late();
        if self.skip.reach.get() {
            if !self.at_skip() {
                self.skip.reach.set(false);
                self.sync_skip();
            }
            return;
        }
        self.skip.over += 1;
        if self.skip.over < 5 && self.skip_place().is_none_or(|p| p.2) {
            return;
        }
        self.skip.still.borrow_mut().take();
        if let Some(w) = self.skip.watch.take() {
            w.store(false, Relaxed);
        }
    }

    /// The page says its button has its look: into the player with it.
    pub fn on_skip_ready(&mut self, svc: Svc) {
        let Some(w) = self.skip.shown.get().filter(|w| w.svc == svc && !self.skip.ready.get()) else { return };
        self.skip.ready.set(true);
        self.place_part(w);
        let ms = self.skip.since.take().map_or(0, |t| t.elapsed().as_millis());
        log(format!("skip ad: {}'s own Skip button is in the {} after {ms} ms", svc.key(), if w.place == Place::Dock { "dock" } else { "mini player" }));
    }

    /// Waited long enough for that.
    pub fn skip_late(&mut self) {
        if let Some(w) = self.skip.shown.get().filter(|_| !self.skip.ready.get() && self.skip.since.get().is_none_or(|t| t.elapsed().as_millis() > READY_MS)) {
            log("skip ad: the page did not say its button is ready");
            self.on_skip_ready(w.svc);
        }
    }

    /// Shows the button in its player, or keeps it just outside that window while it is not ready.
    fn place_part(&self, w: Shown) {
        let Some(view) = self.view(w.svc) else { return };
        let window = self.mini.as_ref().filter(|_| w.place == Place::Mini).map_or(&self.window, |m| &m.window);
        let at = if self.skip.ready.get() { w.at } else { Rect { x: window.inner_size().width as i32 + 8, ..w.at } };
        // The page keeps its size, so the button stays where it said.
        views::show_part(view, self.content(), w.spot, at);
    }

    fn put_skip(&self, w: Shown, first: bool) {
        let Some(view) = self.view(w.svc) else { return };
        let mini = self.mini.as_ref().filter(|_| w.place == Place::Mini);
        if let Some(m) = mini
            && let Err(e) = view.reparent(m.window.hwnd())
        {
            log(format!("skip ad: {}'s button not shown in the mini player: {e}", w.svc.key()));
            return;
        }
        self.waking[w.svc.idx()].set(None);
        self.skip.shown.set(Some(w));
        if first {
            self.skip.ready.set(false);
            if self.skip.since.get().is_none() {
                self.skip.since.set(Some(Instant::now()));
            }
            // The player's own color left and right of the button, for the corners its round ends leave.
            let top = mini.map_or(self.main_hwnd(), |m| m.window.hwnd());
            let (l, r) = self.skip.sides.take().or_else(|| winutil::Shot::of(top).map(|s| s.sides(w.at))).unwrap_or((0x15151b, 0x15151b));
            self.page_cmd(w.svc, "skipSlot", Some(json!({ "on": true, "left": format!("#{l:06x}"), "right": format!("#{r:06x}") })));
        }
        self.place_part(w);
    }

    /// The place for pages changed while the button is in a player: the page behind it takes the new
    /// size. On screen, page and picture go first; the button comes again with a fresh picture.
    pub fn fit_skip(&self, content: Rect) {
        let Some(w) = self.skip.shown.get() else { return };
        if self.skip.reach.get() && self.skip.still.borrow().as_ref().is_some_and(|s| s.part != content) {
            self.skip.reach.set(false);
            self.skip.still.borrow_mut().take();
            self.take_back_skip();
        } else if let Some(v) = self.view(w.svc)
            && views::page_size(v) != Some((content.w, content.h))
        {
            self.place_part(w);
        }
    }

    /// The page goes back to its own place (hidden, or on screen). Also before the mini player
    /// closes: a view goes down with the window it is in.
    pub fn take_back_skip(&self) {
        let Some(old) = self.skip.shown.take() else { return };
        self.skip.ready.set(false);
        self.skip.since.set(None);
        // Out of the player first, still cut to the button: resized while it is there, it would show
        // another part of the page for a moment.
        self.place_part(old);
        winutil::drawn();
        if let Some(view) = self.view(old.svc) {
            let focused = winutil::has_focus_in(view.hwnd().0 as isize);
            if old.place == Place::Mini
                && let Err(e) = view.reparent(self.main_hwnd())
            {
                log(format!("skip ad: {} view not back in the main window: {e}", old.svc.key()));
            }
            // Left without a press, the page takes presses again at once.
            self.page_cmd(old.svc, "skipSlot", Some(json!({ "on": false, "now": self.player.in_ad(old.svc) })));
            self.layout();
            self.apply_visibility();
            // The picture stays on top until the page's button looks like the site's again.
            if let Some(s) = self.skip.still.borrow().as_ref() {
                s.raise();
            }
            // The press gave that page the keyboard; hand it back to the player it was made in,
            // unless the page is what the user is looking at.
            if focused && !(old.place == Place::Dock && self.on_screen(old.svc)) {
                let _ = match (&self.mini, old.place) {
                    (Some(m), Place::Mini) => m.view.focus(),
                    _ => self.frame.focus(),
                };
            }
        }
        log(format!("skip ad: {}'s button put back", old.svc.key()));
    }
}
