// Duetport adapter, shared part. Injected at document start into every frame of a service view;
// acts only in the top frame of the expected host. It reads the page's own Media Session data and
// media element and drives playback through the page's own action handlers. It never blocks,
// skips or speeds up anything. No innerHTML, no eval; the theme is a constructed style sheet.
//
// Called as common(CFG, SVC): CFG = { svc, hosts, theme, css }, SVC = the service file's object
// with adHint(), signedIn(), search(q), collect(q) and open(item).
(function (CFG, SVC) {
  'use strict';
  if (window.top !== window) return;
  if (!CFG.hosts.includes(location.hostname)) return;
  if (window.__duetport) return;

  const post = (type, data) => {
    try { window.ipc.postMessage(JSON.stringify({ svc: CFG.svc, type, data })); } catch (_) { /* not ready */ }
  };
  const later = (fn) => { let queued = false; return () => { if (!queued) { queued = true; queueMicrotask(() => { queued = false; fn(); }); } }; };

  // ---- Media Session ----------------------------------------------------------------------
  const ms = navigator.mediaSession;
  const MSP = window.MediaSession && MediaSession.prototype;
  const handlers = Object.create(null);

  const metaOf = (md) => md ? {
    title: md.title || '', artist: md.artist || '', album: md.album || '',
    artwork: Array.from(md.artwork || []).slice(0, 8).map((a) => ({ src: String(a.src || '').slice(0, 2048), sizes: a.sizes || '' })),
  } : null;
  let lastMeta = '';
  const sendMeta = () => {
    const m = metaOf(ms && ms.metadata);
    const j = JSON.stringify(m);
    if (j !== lastMeta) { lastMeta = j; post('meta', m); }
  };
  let lastActions = '';
  const sendActions = later(() => {
    const list = Object.keys(handlers).filter((k) => handlers[k]).sort();
    const j = list.join(',');
    if (j !== lastActions) { lastActions = j; post('actions', { list }); }
  });

  if (MSP) {
    const origSet = MSP.setActionHandler;
    MSP.setActionHandler = function (action, handler) {
      if (this === ms) { handlers[action] = handler || null; sendActions(); }
      return origSet.call(this, action, handler);
    };
    const md = Object.getOwnPropertyDescriptor(MSP, 'metadata');
    if (md && md.set) {
      Object.defineProperty(MSP, 'metadata', {
        configurable: true, enumerable: md.enumerable,
        get() { return md.get.call(this); },
        set(v) { md.set.call(this, v); if (this === ms) queueMicrotask(sendMeta); },
      });
    }
  }

  // ---- The main media element ---------------------------------------------------------------
  // Spotify plays a muted looping "Canvas" video next to the music, so the music is the element
  // with media keys (DRM) if there is one, else the most recent unmuted one, else the most recent.
  const els = [];
  let main = null;
  const pick = () => {
    // Elements need not be in the document (players often use detached ones).
    return els.find((e) => e.mediaKeys) || els.find((e) => !e.muted && !e.loop) || els[0] || null;
  };
  let lastPlayback = '';
  let lastPlaybackAt = 0;
  const sendPlayback = (force) => {
    const e = main;
    const p = e ? { playing: !e.paused && !e.ended, t: e.currentTime, d: isFinite(e.duration) ? e.duration : null } : { playing: false, t: null, d: null };
    const key = p.playing + '|' + p.d;
    if (force || key !== lastPlayback) { lastPlayback = key; lastPlaybackAt = Date.now(); post('playback', p); }
  };
  const watch = (el) => {
    const i = els.indexOf(el);
    if (i >= 0) els.splice(i, 1);
    els.unshift(el);
    if (els.length > 8) els.length = 8;
    if (el.__dpSeen) return;
    el.__dpSeen = true;
    for (const ev of ['play', 'playing', 'pause', 'ended', 'durationchange', 'seeked', 'emptied']) {
      el.addEventListener(ev, () => {
        if (ev === 'playing' || ev === 'play') { const j = els.indexOf(el); if (j > 0) { els.splice(j, 1); els.unshift(el); } }
        main = pick();
        if (el === main) sendPlayback(ev === 'seeked' || ev === 'playing');
      });
    }
    el.addEventListener('timeupdate', () => {
      // A drift correction now and then; the host moves the position on by itself.
      if (el === main && Date.now() - lastPlaybackAt > 5000) sendPlayback(true);
    });
  };
  const HMP = HTMLMediaElement.prototype;
  const origPlay = HMP.play;
  HMP.play = function () { watch(this); return origPlay.apply(this, arguments); };
  const origSetKeys = HMP.setMediaKeys;
  if (origSetKeys) HMP.setMediaKeys = function () { watch(this); return origSetKeys.apply(this, arguments); };
  document.addEventListener('play', (e) => { if (e.target instanceof HTMLMediaElement) { watch(e.target); main = pick(); sendPlayback(true); } }, true);

  // ---- Ads, account -------------------------------------------------------------------------
  let lastAd = null;
  const checkAd = () => {
    let a = false;
    try { a = !!SVC.adHint(); } catch (_) { a = false; }
    if (a !== lastAd) { lastAd = a; post('ad', { active: a }); }
  };
  let lastSigned;
  const checkAccount = () => {
    let s = null;
    try { s = SVC.signedIn(); } catch (_) { s = null; }
    if (s !== lastSigned) { lastSigned = s; post('account', { signedIn: s }); }
  };

  // ---- Theme --------------------------------------------------------------------------------
  let sheet = null;
  let themeOn = !!CFG.theme;
  const applyTheme = () => {
    try {
      if (!sheet) { sheet = new CSSStyleSheet(); sheet.replaceSync(CFG.css || ''); }
      const list = Array.from(document.adoptedStyleSheets || []);
      const has = list.includes(sheet);
      if (themeOn && !has) document.adoptedStyleSheets = list.concat(sheet);
      if (!themeOn && has) document.adoptedStyleSheets = list.filter((s) => s !== sheet);
      post('theme', { applied: Array.from(document.adoptedStyleSheets).includes(sheet) });
    } catch (_) { post('theme', { applied: false }); }
  };

  // ---- Timers (cheap; a hidden page that plays audio is not throttled) -------------------------
  setInterval(() => { sendMeta(); checkAd(); }, 1000);
  setInterval(() => {
    checkAccount();
    if (themeOn && sheet && !Array.from(document.adoptedStyleSheets).includes(sheet)) applyTheme();
  }, 5000);
  setTimeout(checkAccount, 2500);

  // ---- Search -------------------------------------------------------------------------------
  // The host starts a search; this page sends what it lists for the query as soon as results
  // appear (done: false) and again once the list has settled (done: true), then any later change
  // until the next search or FOLLOW_MS (pages add a second batch late). A MutationObserver
  // notices new results at once, even while this page is hidden and its own timers are
  // throttled; the host also polls ('searchPoll'), which is what settles the list.
  // SVC.search(q) runs the site's own search in place; SVC.collect(q) reads what the page lists
  // for q (or what it lists now, for q = null); SVC.open(item) opens one the site's own way.
  const SETTLE_MS = 350;
  const FOLLOW_MS = 8000;
  const sig = (r) => (r && r.state === 'empty') ? 'EMPTY' : ((r && r.items) || []).map((i) => i.kind + '|' + i.title + '|' + (i.href || '') + '|' + (i.art ? 1 : 0)).join(String.fromCharCode(10));
  let srch = null;
  let found = { id: 0, items: [] };
  let watcher = null;
  const stopWatching = () => { if (watcher) { watcher.disconnect(); watcher = null; } };
  const send = (items, done) => {
    found = { id: srch.id, items };
    post('results', { id: srch.id, done, items: items.map((it, idx) => ({ kind: it.kind, title: it.title, subtitle: it.subtitle || '', art: it.art || null, explicit: !!it.explicit, idx })) });
    if (done) srch.settled = true;
  };
  // Reads the page; sends a changed list right away and the settled one after SETTLE_MS quiet.
  const look = (fromPoll) => {
    if (!srch) return;
    const now = Date.now();
    if (srch.settled && now - srch.at > FOLLOW_MS) { srch = null; stopWatching(); return; }
    let r = null;
    try { r = SVC.collect(srch.q); } catch (_) { r = null; }
    if (!r) return;
    const empty = r.state === 'empty';
    const items = empty ? [] : (r.items || []).slice(0, 20);
    if (!empty && !items.length) return;
    const s = sig(r);
    // The previous search's results (or its "no results" page) can stay up for a moment,
    // sometimes after the address already shows the new query.
    if (s === srch.before && now - srch.at < 1500) return;
    if (s !== srch.last) {
      srch.last = s; srch.changed = now;
      // "No results" is only sent once it holds, so a page between two lists is not taken for it.
      if (!empty || srch.settled) send(items, srch.settled);
      return;
    }
    if (fromPoll && !srch.settled && now - srch.changed >= SETTLE_MS) send(items, true);
  };
  const searchStart = (a) => {
    if (!a || typeof a.q !== 'string') return;
    stopWatching();
    let before = '';
    try { before = sig(SVC.collect(null)); } catch (_) { before = ''; }
    srch = { id: a.id, q: a.q, before, last: null, changed: 0, at: Date.now(), seen: 0, settled: false };
    try { SVC.search(a.q); } catch (_) { post('results', { id: a.id, error: 'This page cannot search right now' }); srch = null; return; }
    // Coalesce bursts of DOM changes: at most one read per 60 ms; the host's poll catches the rest.
    watcher = new MutationObserver(() => {
      if (!srch) return;
      const now = Date.now();
      if (now - srch.seen < 60) return;
      srch.seen = now;
      look(false);
    });
    watcher.observe(document.body || document.documentElement, { subtree: true, childList: true, characterData: true });
  };
  const searchPoll = () => look(true);
  const pickResult = (a) => {
    if (!a || a.id !== found.id) return;
    let it = found.items[a.idx];
    // The list may have filled in since the frame drew it; find the same title again.
    if (it && typeof a.title === 'string' && it.title !== a.title) it = found.items.find((x) => x.title === a.title);
    if (it) { try { SVC.open(it); } catch (_) { /* the page changed under us */ } }
  };

  // Ctrl+K inside a service page opens Duetport's search.
  window.addEventListener('keydown', (e) => {
    if (e.ctrlKey && !e.altKey && !e.shiftKey && !e.metaKey && (e.key === 'k' || e.key === 'K')) {
      e.preventDefault(); e.stopPropagation();
      post('key', { name: 'search' });
    }
  }, true);

  // ---- Commands from the host -----------------------------------------------------------------
  const call = (action) => {
    const h = handlers[action];
    if (typeof h === 'function') { try { h({ action }); return true; } catch (_) { return false; } }
    return false;
  };
  const playing = () => !!(main && !main.paused && !main.ended);
  const cmd = (name, arg) => {
    switch (name) {
      case 'play': if (!call('play') && main) main.play(); break;
      case 'pause': if (!call('pause') && main) main.pause(); break;
      case 'toggle': cmd(playing() ? 'pause' : 'play'); break;
      case 'next': call('nexttrack'); break;
      case 'previous': call('previoustrack'); break;
      case 'theme': themeOn = !!arg; applyTheme(); break;
      case 'search': searchStart(arg); break;
      case 'searchPoll': searchPoll(); break;
      case 'pick': pickResult(arg); break;
      case 'resend':
        lastMeta = ''; lastActions = ''; lastAd = null; lastSigned = undefined;
        sendMeta(); sendActions(); sendPlayback(true); checkAd(); checkAccount(); applyTheme();
        break;
    }
  };
  Object.defineProperty(window, '__duetport', { value: Object.freeze({ cmd }) });

  post('ready', { url: location.origin + location.pathname });
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', applyTheme, { once: true });
  else applyTheme();
})
