// Duetport adapter, shared part. Injected at document start into every frame of a service view;
// acts only in the top frame of the expected host. It reads the page's own Media Session data and
// media element and drives playback through the page's own action handlers. It never blocks,
// skips or speeds up anything by itself; the only skip is the user pressing Skip ad, which
// presses the site's own Skip button when the site shows one. No innerHTML, no eval; the theme
// is a constructed style sheet.
//
// Called as common(CFG, SVC): CFG = { svc, hosts, theme, css }, SVC = the service file's object
// with adHint(), signedIn(), search(q), collect(q) and open(item), and optionally link() (the
// playing track's own link), adSkip() (the site's own Skip button, when it is up), play(link)
// (open a track link and start it), picks() (what the site's home page shows), likeNow() (the
// playing song's like button: { button, liked }), likeOf(item) (a search result's) and
// rowAt(el) (the song row `el` is in: { row, link, title, artist, art }, or null). SVC.playing()
// (whether the page's music plays), SVC.media() (its media element) and SVC.touchedAt() (the last
// real click or key) are added here.
// dropPlay() (another command takes over from a start still being watched).
// lyrics (optional): the site's own lyrics for the playing song: state() = 'open', 'closed',
// 'off' (none for this song), 'signin' or null (its button is not there), isOpen() (also while
// off), busy() (optional: not to be pressed now), press(on), read() =
// { lines: [{ text, start }], credit }.
// canSeek() and seek(seconds) (optional): for a site without a seek handler of its own.
// ownAudioGraph (optional, true): the site plays through Web Audio itself, so the volume boost
// never routes its media elements (that would take them from the site's own graph).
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

  const linkNow = () => { try { return SVC.link ? SVC.link() || null : null; } catch (_) { return null; } };
  const metaOf = (md) => md ? {
    title: md.title || '', artist: md.artist || '', album: md.album || '',
    artwork: Array.from(md.artwork || []).slice(0, 8).map((a) => ({ src: String(a.src || '').slice(0, 2048), sizes: a.sizes || '' })),
    link: linkNow(),
  } : null;
  let lastMeta = '';
  let lastLiked;
  let songKey = '';
  let songAt = 0; // when the song on this page last changed
  const sendMeta = () => {
    const m = metaOf(ms && ms.metadata);
    const k = m ? m.title + '\u001f' + m.artist : '';
    if (k && k !== songKey) { songKey = k; songAt = Date.now(); lyTick(); }
    const j = JSON.stringify(m);
    // A new song forgets its liked state on the host's side: say it again on the next check.
    if (j !== lastMeta) { lastMeta = j; post('meta', m); lastLiked = undefined; }
  };
  let lastActions = '';
  const canSeek = () => { try { return !!(SVC.canSeek && SVC.canSeek()); } catch (_) { return false; } };
  const sendActions = later(() => {
    const list = Object.keys(handlers).filter((k) => handlers[k]);
    if (!list.includes('seekto') && canSeek()) list.push('seekto');
    list.sort();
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
  let wasPlaying = false;
  let lastInput = 0;
  for (const ev of ['pointerdown', 'keydown']) addEventListener(ev, (e) => { if (e.isTrusted) lastInput = Date.now(); }, true);
  const sendPlayback = (force) => {
    const e = main;
    const p = e ? { playing: !e.paused && !e.ended, t: e.currentTime, d: isFinite(e.duration) ? e.duration : null } : { playing: false, t: null, d: null };
    const key = p.playing + '|' + p.d;
    if (force || key !== lastPlayback) {
      // Stopped right after a real click or key in the page: the user paused it, not the site.
      if (wasPlaying && !p.playing && Date.now() - lastInput < 1500) post('userpause', {});
      wasPlaying = p.playing;
      lastPlayback = key; lastPlaybackAt = Date.now(); post('playback', p);
    }
  };
  const watch = (el) => {
    const i = els.indexOf(el);
    if (i >= 0) els.splice(i, 1);
    els.unshift(el);
    if (els.length > 8) els.length = 8;
    if (el.__dpSeen) return;
    el.__dpSeen = true;
    if (level !== 1) applyVolume(el);
    if (level > 1 && !el.paused) route(el);
    for (const ev of ['play', 'playing', 'pause', 'ended', 'durationchange', 'seeked', 'emptied']) {
      el.addEventListener(ev, () => {
        if (ev === 'playing' || ev === 'play') { const j = els.indexOf(el); if (j > 0) { els.splice(j, 1); els.unshift(el); } }
        if (ev === 'playing' && level > 1) route(el);
        main = pick();
        if (el === main) sendPlayback(ev === 'seeked' || ev === 'playing');
      });
    }
    el.addEventListener('timeupdate', () => {
      // A drift correction now and then; the host moves the position on by itself.
      if (el === main && Date.now() - lastPlaybackAt > 5000) sendPlayback(true);
      if (el === main) nearEnd(el);
    });
    el.addEventListener('ended', () => { if (el === main && !el.__dpHeld) post('ended', { held: false }); });
  };

  // ---- Hold at the end --------------------------------------------------------------------
  // While the host says what comes next (a queued song, or a sleep timer set to the end of the
  // song), this page pauses its own player just before the song ends, so the site does not go
  // on to a song of its own choosing, and says so ('ended'). Never during an ad: an ad always
  // plays to its end. A song held once is not held again if the user plays its last moment.
  const HOLD_LEAD_S = 1.5; // from here to the end a timer is set, finer than timeupdate's ~250 ms
  const HOLD_CUT_S = 0.12; // the pause lands this long before the end (SVC.holdCut: a site that fades first)
  // A hidden page that has gone silent (a song with a silent ending) gets its timers once a second,
  // far too coarse for the pause above. The player's own position events keep coming every
  // ~0.26 s, so with slow timers the pause is made on the last of those: up to this much earlier.
  const HOLD_SLOW_S = 0.3;
  let hold = false;
  let holdTimer = 0;
  let slowProbe = 0; // when a 50 ms timer was set; still waiting 200 ms later = slow timers
  let slowTimers = false;
  let heldSong = '';
  const adNow = () => { try { return !!SVC.adHint(); } catch (_) { return false; } };
  const songOf = (el) => lastMeta + '|' + Math.round(el.duration);
  const holdNow = (el) => {
    holdTimer = 0;
    if (!hold || el !== main || el.paused || el.ended || lastAd || adNow() || heldSong === songOf(el)) return;
    if (el.duration - el.currentTime > HOLD_LEAD_S + 1) return; // late: this is another song already
    heldSong = songOf(el);
    el.__dpHeld = true;
    let force = 0;
    let forced = false;
    const from = el.duration - el.currentTime;
    const asked = Date.now();
    // SoundCloud sometimes empties its player instead of pausing it, with no pause event (seen
    // 2026-12-19). That is as good as paused; how much was left then follows from the request.
    const done = (ev) => {
      el.removeEventListener('pause', done);
      el.removeEventListener('emptied', done);
      clearTimeout(force);
      post('ended', { held: true, left: Math.max(0, ev.type === 'emptied' ? from - (Date.now() - asked) / 1000 : el.duration - el.currentTime), forced });
      setTimeout(() => { el.__dpHeld = false; }, 1000);
    };
    el.addEventListener('pause', done);
    el.addEventListener('emptied', done);
    // The site's own pause keeps its own state right (a media element paused behind Spotify's
    // back left its button on "Pause" once). Only if the site does nothing is the media paused.
    if (call('pause')) force = setTimeout(() => { if (!el.paused) { forced = true; el.pause(); } }, 400);
    else { forced = true; el.pause(); }
  };
  function nearEnd(el) {
    // Once a held song is well back from its end (the same song queued again, or started
    // over), it can be held again.
    if (heldSong && el.duration - el.currentTime > HOLD_LEAD_S + 1) heldSong = '';
    if (!hold || el.paused || lastAd) return;
    const d = el.duration;
    if (!isFinite(d) || d < 5) return;
    const left = (d - el.currentTime) / (el.playbackRate || 1);
    if (left > HOLD_LEAD_S || left <= 0) { slowTimers = false; return; }
    if (slowProbe && performance.now() - slowProbe > 200) slowTimers = true;
    if (!slowProbe) { slowProbe = performance.now(); setTimeout(() => { slowProbe = 0; }, 50); }
    if (slowTimers && left <= (SVC.holdCut || HOLD_CUT_S) + HOLD_SLOW_S) {
      clearTimeout(holdTimer);
      holdNow(el);
      return;
    }
    if (holdTimer) return;
    holdTimer = setTimeout(() => holdNow(el), Math.max(0, (left - (SVC.holdCut || HOLD_CUT_S)) * 1000));
  }
  const setHold = (on) => {
    hold = !!on;
    if (!hold && holdTimer) { clearTimeout(holdTimer); holdTimer = 0; }
  };
  const HMP = HTMLMediaElement.prototype;

  // ---- Volume -------------------------------------------------------------------------------
  // Duetport's own level for this service, 0 to 2, scales whatever the site sets with its own
  // slider: up to 1 the element plays at site volume x level, and the site still reads back its
  // own value, so the two never fight. That part goes through a square, so half way sounds about
  // half as loud. Above 1 the element stays at the site's volume and the boost below raises it.
  let level = 1;
  const siteVol = new WeakMap();
  const VOL = Object.getOwnPropertyDescriptor(HMP, 'volume');
  const gainOf = () => Math.min(1, level) * Math.min(1, level);
  const applyVolume = (el) => {
    if (!VOL) return;
    const v = siteVol.has(el) ? siteVol.get(el) : VOL.get.call(el);
    siteVol.set(el, v);
    VOL.set.call(el, Math.min(1, v * gainOf()));
  };
  if (VOL && VOL.get && VOL.set) {
    Object.defineProperty(HMP, 'volume', {
      configurable: true, enumerable: VOL.enumerable,
      get() { return siteVol.has(this) ? siteVol.get(this) : VOL.get.call(this); },
      set(v) {
        const n = Number(v);
        if (!(n >= 0 && n <= 1)) { VOL.set.call(this, v); return; } // the browser's own error
        siteVol.set(this, n);
        VOL.set.call(this, Math.min(1, n * gainOf()));
      },
    });
  }

  // ---- Boost above 100% ----------------------------------------------------------------------
  // A media element cannot play louder than its volume of 1, so past 100% the sound goes
  // through Web Audio: a gain of `level` (2 = twice the amplitude) and a limiter that keeps
  // peaks under full scale instead of clipping. Two ways in:
  // - a site that plays through Web Audio itself (SoundCloud) has whatever it connects to the
  //   speakers redirected into our gain, from the page's first script on;
  // - for plain media elements (YouTube Music, Spotify) we route the element ourselves, but only
  //   once the level goes past 100%: until then nothing changes for them.
  // At 100% or less the gain is 1 and the limiter is left out, so the sound is untouched.
  const AN = window.AudioNode && AudioNode.prototype;
  const origConnect = AN && AN.connect;
  const origDisconnect = AN && AN.disconnect;
  const boosts = []; // { ctx, gain, limit, limited, inputs, meters }
  const ours = new WeakSet(); // our own nodes, which connect straight through
  const siteRouted = new WeakSet(); // elements the site put into Web Audio itself
  const routed = new WeakSet(); // elements we put into Web Audio
  const routedEls = [];
  let ownCtx = null;
  // Our context runs only while one of its elements plays. A running context, even a silent one,
  // stalls the timers of a hidden page (a 2 s timer had not fired after 5 s; seen 2026-12-20),
  // and the hidden pages' searches and queue holds run on timers.
  const syncCtx = () => {
    if (!ownCtx || ownCtx.state === 'closed') return;
    const busy = routedEls.some((e) => !e.paused);
    if (busy && ownCtx.state !== 'running') ownCtx.resume().catch(() => {});
    else if (!busy && ownCtx.state === 'running') ownCtx.suspend().catch(() => {});
  };
  const boostGain = () => Math.max(1, Math.min(2, level));
  const wireBoost = (b) => {
    const g = boostGain();
    b.gain.gain.setTargetAtTime(g, b.ctx.currentTime, 0.02);
    const limited = g > 1;
    if (limited === b.limited) return;
    b.limited = limited;
    try {
      origDisconnect.call(b.gain);
      origConnect.call(b.gain, limited ? b.limit : b.ctx.destination);
      if (b.meters) origConnect.call(b.gain, b.meters.gained);
    } catch (e) { /* a closed context: nothing to wire */ }
  };
  const boostOf = (ctx) => {
    let b = boosts.find((x) => x.ctx === ctx);
    if (b) return b;
    const gain = ctx.createGain();
    const limit = ctx.createDynamicsCompressor();
    limit.threshold.value = -1; limit.knee.value = 0; limit.ratio.value = 20;
    limit.attack.value = 0.001; limit.release.value = 0.1;
    ours.add(gain); ours.add(limit);
    origConnect.call(limit, ctx.destination);
    b = { ctx, gain, limit, limited: null, inputs: [], meters: null };
    boosts.push(b);
    wireBoost(b);
    return b;
  };
  // The speakers of any context, in any frame: a node that is its own context's destination.
  const isDest = (d) => !!d && typeof d === 'object' && !!d.context && d.context.destination === d;
  const patched = new WeakSet();
  const patchAudio = (win) => {
    const P = win && win.AudioNode && win.AudioNode.prototype;
    if (!P || patched.has(P) || !origConnect || !origDisconnect) return;
    patched.add(P);
    P.connect = function (dest) {
      if (isDest(dest) && !ours.has(this)) {
        const b = boostOf(dest.context);
        origConnect.apply(this, [b.gain].concat(Array.prototype.slice.call(arguments, 1)));
        b.inputs.push(this);
        if (b.meters) origConnect.call(this, b.meters.pre);
        return dest;
      }
      return origConnect.apply(this, arguments);
    };
    P.disconnect = function (dest) {
      if (isDest(dest) && !ours.has(this)) {
        const b = boosts.find((x) => x.ctx === dest.context);
        return b ? origDisconnect.apply(this, [b.gain].concat(Array.prototype.slice.call(arguments, 1))) : undefined;
      }
      return origDisconnect.apply(this, arguments);
    };
    const AC = win.AudioContext && win.AudioContext.prototype;
    const mes = AC && AC.createMediaElementSource;
    if (mes) AC.createMediaElementSource = function (el) { if (!routed.has(el)) siteRouted.add(el); return mes.apply(this, arguments); };
  };
  patchAudio(window);
  // A site can take fresh audio classes from a blank frame of its own (SoundCloud does), so a
  // same-origin frame is patched the moment the page first reaches into it.
  const IF = window.HTMLIFrameElement && HTMLIFrameElement.prototype;
  for (const name of ['contentWindow', 'contentDocument']) {
    const d = IF && Object.getOwnPropertyDescriptor(IF, name);
    if (!d || !d.get) continue;
    Object.defineProperty(IF, name, {
      configurable: true, enumerable: d.enumerable,
      get() {
        const v = d.get.call(this);
        try { patchAudio(name === 'contentWindow' ? v : v && v.defaultView); } catch (e) { /* another origin: not ours to touch */ }
        return v;
      },
    });
  }
  const route = (el) => {
    if (level <= 1 || el.muted || routed.has(el) || siteRouted.has(el) || !window.AudioContext || !origConnect || SVC.ownAudioGraph) return;
    try {
      if (!ownCtx) ownCtx = new AudioContext();
      // Never route into a context that is not running: the element would go silent.
      if (ownCtx.state !== 'running') { ownCtx.resume().then(() => { if (ownCtx.state === 'running') route(el); }, () => {}); return; }
      routed.add(el);
      const src = ownCtx.createMediaElementSource(el);
      routedEls.push(el);
      for (const ev of ['play', 'playing', 'pause', 'ended', 'emptied']) el.addEventListener(ev, syncCtx);
      ours.add(src);
      const b = boostOf(ownCtx);
      origConnect.call(src, b.gain);
      b.inputs.push(src);
      if (b.meters) origConnect.call(src, b.meters.pre);
    } catch (e) {
      routed.delete(el);
      siteRouted.add(el);
    }
  };
  const setLevel = (v) => {
    const n = Number(v);
    if (!(n >= 0 && n <= 2)) return;
    level = n;
    const all = new Set(els.concat(Array.from(document.querySelectorAll('audio, video'))));
    all.forEach(applyVolume);
    boosts.forEach(wireBoost);
    if (level > 1) all.forEach((el) => { if (!el.paused) route(el); });
  };

  const origPlay = HMP.play;
  HMP.play = function () { watch(this); return origPlay.apply(this, arguments); };
  const origSetKeys = HMP.setMediaKeys;
  if (origSetKeys) HMP.setMediaKeys = function () { watch(this); return origSetKeys.apply(this, arguments); };
  document.addEventListener('play', (e) => { if (e.target instanceof HTMLMediaElement) { watch(e.target); main = pick(); sendPlayback(true); } }, true);

  // ---- Ads, account -------------------------------------------------------------------------
  let lastAd = null;
  let lastSkip = null;
  const skipButton = () => { try { return SVC.adSkip ? SVC.adSkip() : null; } catch (_) { return null; } };
  const checkAd = () => {
    let a = false;
    try { a = !!SVC.adHint(); } catch (_) { a = false; }
    if (a !== lastAd) { const over = lastAd; lastAd = a; post('ad', { active: a }); if (over && ringTick) placeRing(); }
    const s = a && !!skipButton();
    if (s !== lastSkip) { lastSkip = s; post('adskip', { skippable: s }); }
    skipSpot(s ? skipButton() : null);
  };
  // Where the site's own Skip button is, in physical pixels, while a press there reaches it: the app
  // shows that part of the page in its dock, so the user presses the real button from anywhere. The
  // page never moves or presses it.
  let lastSpot = null, lastLabel = null, spotTick = 0;
  function skipSpot(b) {
    let at = null;
    if (b) {
      const r = b.getBoundingClientRect(), k = devicePixelRatio;
      const top = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2);
      const inside = r.left >= 0 && r.top >= 0 && r.right <= innerWidth && r.bottom <= innerHeight;
      if (inside && top && (top === b || b.contains(top))) at = { x: Math.round(r.left * k), y: Math.round(r.top * k), w: Math.round(r.width * k), h: Math.round(r.height * k) };
    }
    if (b && slotUntil === Infinity) dress(b, at);
    const label = b ? (b.textContent || '').replace(/\s+/g, ' ').trim() : lastLabel;
    if (label !== lastLabel) { lastLabel = label; post('skiplabel', { text: label }); }
    const s = at && [at.x, at.y, at.w, at.h].join();
    if (s !== lastSpot) { lastSpot = s; post('skipspot', at); }
    // While it is up: notice at once that it moved, or that the ad is over.
    if (b && !spotTick) spotTick = setInterval(checkAd, 100);
    if (!b && spotTick) { clearInterval(spotTick); spotTick = 0; }
  }
  // While only that button is on show, a press that lands beside it (the second one of a double
  // click, after the button is gone) must not reach the player, which would pause the song.
  // It counts for half a second more once the button has gone back: on a busy PC that second
  // press can arrive after it.
  let slotUntil = 0;
  for (const t of ['pointerdown', 'pointerup', 'mousedown', 'mouseup', 'click', 'dblclick', 'auxclick', 'contextmenu', 'wheel', 'mousemove', 'pointermove']) {
    window.addEventListener(t, (e) => {
      if (performance.now() >= slotUntil || !e.isTrusted) return;
      const b = lastAd && skipButton();
      const on = b && (e.target === b || b.contains(e.target));
      if (on && t !== 'contextmenu' && t !== 'wheel') return;
      e.stopImmediatePropagation();
      if (e.cancelable) e.preventDefault();
    }, { capture: true, passive: false });
  }
  // In a player the site's button looks like Duetport's own Skip ad, which it takes the place of: the
  // same solid pill. It stays the site's button, with its words, in its place and size; only its
  // colors change, and what makes it see-through (YouTube fades it after a few seconds). Around its
  // round ends comes the player's own color instead of the video.
  let undressing = 0, dressed = null, dressing = null, frameHost = null, sides = ['#26262f', '#26262f'];
  const MARK = 'data-duetport-skip';
  // The button may stand between two pixels, the player's place for it never does: this moves its words by the rest.
  const pad = (y, x) => [y, -x, -y, x].map((v) => Math.max(0, 2 * v).toFixed(3) + 'px').join(' ');
  function dress(b, at) {
    if (!at || (dressed === b && b.hasAttribute(MARK))) return;
    undress();
    dressed = b;
    const r = b.getBoundingClientRect(), k = devicePixelRatio, B = '[' + MARK + '=b][' + MARK + ']';
    if (!dressing) { dressing = new CSSStyleSheet(); document.adoptedStyleSheets = document.adoptedStyleSheets.concat(dressing); }
    dressing.replaceSync('[' + MARK + '=up][' + MARK + ']{opacity:1!important;filter:none!important;transition:none!important;animation:none!important}'
      + B + '{display:inline-flex!important;align-items:center!important;justify-content:center!important;gap:6px!important;box-sizing:border-box!important;'
      + 'width:' + r.width + 'px!important;height:' + r.height + 'px!important;min-width:0!important;padding:' + pad(at.y / k - r.top, at.x / k - r.left) + '!important;border:0!important;will-change:transform!important;border-radius:999px!important;'
      + 'background:#ffcf7a!important;color:#1c1608!important;box-shadow:0 0 0 1px #ffcf7a!important;outline:none!important;opacity:1!important;filter:none!important;cursor:pointer!important;'
      + 'font:650 12.5px/1.4 "Segoe UI Variable Text","Segoe UI",system-ui,sans-serif!important;letter-spacing:normal!important;white-space:nowrap!important;text-shadow:none!important;text-transform:none!important;transition:none!important;animation:none!important}'
      + B + ' *{margin:0!important;padding:0!important;color:inherit!important;font:inherit!important;letter-spacing:inherit!important;text-shadow:none!important;background:none!important;opacity:1!important;width:auto!important;height:auto!important;min-width:0!important;transition:none!important;animation:none!important}'
      + B + '>*{display:inline-flex!important;align-items:center!important}'
      + B + ' svg{width:14px!important;height:14px!important;display:block!important}' + B + ' svg *{fill:currentColor!important}');
    b.setAttribute(MARK, 'b');
    for (let e = b.parentElement; e && e !== document.body; e = e.parentElement) if (getComputedStyle(e).opacity !== '1') e.setAttribute(MARK, 'up');
    if (!frameHost) {
      frameHost = document.createElement('div');
      for (const [n, v] of [['position', 'fixed'], ['z-index', '2147483647'], ['margin', '0'], ['padding', '0'], ['pointer-events', 'none'], ['line-height', '0']]) frameHost.style.setProperty(n, v, 'important');
      frameHost.setAttribute('aria-hidden', 'true');
    }
    const root = frameHost.shadowRoot || frameHost.attachShadow({ mode: 'open' });
    // One half in the color left of it, the other in the one on the right.
    root.replaceChildren(...sides.map((c, i) => {
      const e = document.createElement('div');
      for (const [n, v] of [['position', 'absolute'], ['inset', '0'], ['border-radius', '999px'], ['box-shadow', '0 0 0 40px ' + c], ['clip-path', i ? 'inset(-40px -40px -40px 50%)' : 'inset(-40px 50% -40px -40px)']]) e.style.setProperty(n, v);
      return e;
    }));
    for (const [n, v] of [['left', at.x], ['top', at.y], ['width', at.w], ['height', at.h]]) frameHost.style.setProperty(n, v / k + 'px', 'important');
    document.documentElement.appendChild(frameHost);
  }
  function undress() {
    if (!dressed) return;
    dressed = null;
    document.querySelectorAll('[' + MARK + ']').forEach((e) => e.removeAttribute(MARK));
    if (frameHost) frameHost.remove();
  }
  function skipSlot(a) {
    if (a && a.on) {
      slotUntil = Infinity;
      clearTimeout(undressing);
      undress(); // the player's colors may be others now
      sides = [a.left || sides[0], a.right || sides[1]];
      checkAd();
      requestAnimationFrame(() => requestAnimationFrame(() => post('skipready', {})));
    } else {
      if (slotUntil === Infinity) slotUntil = performance.now() + (a && a.now ? 0 : 500);
      // The page goes back to its place first; seen changing here, the button would flicker.
      clearTimeout(undressing);
      undressing = setTimeout(undress, 60);
    }
    if (ringTick) placeRing(); // only the ad it was asked for has a ring
  }
  // Skip ad was pressed with the keyboard, or while the button could not come to the player: a ring
  // around the site's own Skip button shows where to press. It is drawn over the page, lets every
  // click through and follows the button until the ad is over. After a press on Skip ad
  // the button also gets the keyboard focus, so Enter works.
  const RING = 5;
  let ringHost = null, ringTick = 0;
  const placeRing = () => {
    const b = lastAd && skipButton();
    if (!lastAd) { clearInterval(ringTick); ringTick = 0; }
    const r = b && b.getBoundingClientRect();
    const st = ringHost.style, on = !!r && r.width > 0 && slotUntil !== Infinity; // not while the button is in a player
    st.setProperty('display', on ? 'block' : 'none', 'important');
    if (!on) return;
    for (const [k, v] of [['left', r.left - RING], ['top', r.top - RING], ['width', r.width + 2 * RING], ['height', r.height + 2 * RING]]) st.setProperty(k, v + 'px', 'important');
  };
  const pointAtSkip = (focus) => {
    const b = lastAd && skipButton();
    if (!b) return;
    if (!ringHost) {
      ringHost = document.createElement('div');
      for (const [k, v] of [['position', 'fixed'], ['z-index', '2147483646'], ['margin', '0'], ['padding', '0'], ['pointer-events', 'none'], ['display', 'none']]) ringHost.style.setProperty(k, v, 'important');
      ringHost.setAttribute('aria-hidden', 'true');
      const root = ringHost.attachShadow({ mode: 'closed' });
      const sh = new CSSStyleSheet();
      sh.replaceSync(':host{all:initial}div{box-sizing:border-box;width:100%;height:100%;border-radius:999px;border:3px solid #ffce73;box-shadow:0 0 0 3px rgba(0,0,0,.55),0 0 22px 6px rgba(255,206,115,.55)}'
        + '@media (prefers-reduced-motion:no-preference){div{animation:p 1s ease-in-out infinite}@keyframes p{50%{transform:scale(1.06)}}}');
      root.adoptedStyleSheets = [sh];
      root.appendChild(document.createElement('div'));
      document.documentElement.appendChild(ringHost);
    }
    if (focus) { try { b.focus({ preventScroll: true }); } catch (_) { /* not focusable */ } }
    placeRing();
    if (!ringTick) ringTick = setInterval(placeRing, 100);
  };
  // ---- Likes --------------------------------------------------------------------------------
  // Only the user's click on a heart presses a like button, and only one that is not pressed
  // yet: pressing it again would undo the like (or open Spotify's playlist dialog).
  const likeNow = () => { try { return SVC.likeNow ? SVC.likeNow() : null; } catch (_) { return null; } };
  const likeOf = (it) => { try { return it && SVC.likeOf ? SVC.likeOf(it) : null; } catch (_) { return null; } };
  const checkLiked = () => {
    const l = lastAd ? null : likeNow();
    const v = l ? !!l.liked : null;
    if (v !== lastLiked) { lastLiked = v; post('liked', { liked: v }); }
  };
  const likePlaying = () => {
    const l = !lastAd && likeNow();
    if (l && !l.liked) l.button.click();
    for (const ms of [300, 1000, 2500]) setTimeout(checkLiked, ms);
  };
  // A like on a picked match; the host polls ('likePoll') until it shows or LIKE_WAIT_MS pass.
  const LIKE_WAIT_MS = 4000;
  let likeFound = { id: 0, items: [] };
  // Where the page was before a like search moved it to the site's search page; it goes back
  // there when the like list closes, so the user finds the page as they left it.
  let likeFrom = null;
  // While the page is stepping back: { from, next }. A step cannot be called off, so a search
  // that arrives then waits in `next` for it to land (else the step undoes the new search).
  let backing = null;
  // Runs fn in a task of its own, at once also in a hidden page (whose timers may wait 1 s).
  const soon = (fn) => { const c = new MessageChannel(); c.port1.onmessage = () => { c.port1.close(); fn(); }; c.port2.postMessage(0); };
  // Starts a track by its own link; while the page steps back from a lookup, right after that.
  const startTrack = (link) => {
    if (backing) { backing.play = link; return; }
    try { SVC.play(link); } catch (_) { /* page changed */ }
  };
  const likeEnd = () => {
    if (early && early.mode !== 'search') early = null;
    if (backing && backing.next && backing.next.mode !== 'search') backing.next = null;
    const from = likeFrom;
    likeFrom = null;
    if (srch && srch.mode !== 'search') { srch = null; stopWatching(); }
    try { if (SVC.likeEnd) SVC.likeEnd(); } catch (_) { /* page changed */ }
    if (!from || backing) return;
    // One step back per search it made (the user may have changed the words), at most 3.
    let tries = 0;
    const me = backing = { from, next: null, play: null };
    const step = () => {
      const next = me.next;
      if (next || location.href === from || tries++ >= 3) {
        backing = null;
        if (next) {
          if (next.mode !== 'search') likeFrom = from; // it still ends where the user was
          searchStart(next.a, next.mode);
        }
        if (me.play) startTrack(me.play);
        return;
      }
      let landed = false;
      const land = () => { if (landed) return; landed = true; removeEventListener('popstate', popped); clearTimeout(late); soon(step); };
      // Sites send popstate events of their own; only the browser's is our step landing.
      const popped = (e) => { if (e.isTrusted) land(); };
      const late = setTimeout(land, 1500);
      addEventListener('popstate', popped);
      history.back();
    };
    step();
  };
  let saving = null;
  const likeDone = (ok) => { if (saving) { post('likeSaved', { id: saving.id, idx: saving.idx, ok }); saving = null; } };
  // Presses the match's like button once. A row may not have drawn its button yet (Spotify draws
  // it only for a hovered row, and likeOf has just asked for it): the next poll tries again.
  const tryLike = () => {
    const l = likeOf(saving.it);
    if (l && l.liked) { likeDone(true); return; }
    if (l && !saving.clicked) {
      saving.clicked = true;
      try { l.button.click(); } catch (_) { likeDone(false); }
    } else if (Date.now() > saving.until) likeDone(false);
  };
  const likePick = (a) => {
    if (!a || a.id !== likeFound.id || saving) return;
    let it = likeFound.items[a.idx];
    if (it && typeof a.title === 'string' && it.title !== a.title) it = likeFound.items.find((x) => x.title === a.title);
    saving = { id: a.id, idx: a.idx, it, until: Date.now() + LIKE_WAIT_MS, clicked: false };
    if (!it) { likeDone(false); return; }
    tryLike();
  };
  const likePoll = () => { if (saving) tryLike(); };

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
  setInterval(() => { sendMeta(); sendActions(); checkAd(); checkLiked(); }, 1000);
  setInterval(() => {
    checkAccount();
    checkPicks();
    if (themeOn && sheet && !Array.from(document.adoptedStyleSheets).includes(sheet)) applyTheme();
  }, 5000);
  setTimeout(() => { checkAccount(); checkPicks(); }, 2500);

  // ---- Home picks ---------------------------------------------------------------------------
  // What the site's own home page shows, read while the page is on its home (read only).
  let picks = { v: 0, items: [] };
  let lastPicks = '';
  function checkPicks() {
    if (!SVC.picks) return;
    let items = [];
    try { items = (SVC.picks() || []).slice(0, 12); } catch (_) { items = []; }
    if (!items.length) return;
    const s = items.map((i) => i.kind + '|' + i.title + '|' + (i.art ? 1 : 0)).join(String.fromCharCode(10));
    if (s === lastPicks) { picks.items = items; return; }
    lastPicks = s;
    picks = { v: picks.v + 1, items };
    post('picks', { v: picks.v, items: items.map((it, idx) => ({ kind: it.kind, title: it.title, subtitle: it.subtitle || '', art: it.art || null, idx })) });
  }
  const openPick = (a) => {
    if (!a || a.v !== picks.v) return;
    let it = picks.items[a.idx];
    if (it && typeof a.title === 'string' && it.title !== a.title) it = picks.items.find((x) => x.title === a.title);
    // If the home page was left since, open() falls back to the item's own link.
    if (it) { try { SVC.open(it); } catch (_) { /* changed under us */ } }
  };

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
  // A like search (mode 'like') lists only songs the page shows a like button for, top 5.
  // Spotify draws a row's like button only while the row is hovered; likeOf asks for it, and it
  // shows a moment later. Until then (at most LIKE_DRAW_MS) the list is not sent as settled, so
  // a search whose rows are still drawing their buttons is not reported as "no songs found".
  const LIKE_DRAW_MS = 2500;
  const sendMatches = (items, done) => {
    const all = items.filter((it) => it.kind === 'song');
    const songs = all.filter((it) => likeOf(it)).slice(0, 5);
    if (done && songs.length < Math.min(5, all.length) && Date.now() - srch.changed < LIKE_DRAW_MS) done = false;
    const s = songs.map((it) => (it.href || it.title) + (likeOf(it).liked ? '+' : '')).join(String.fromCharCode(10));
    if (s === srch.sentLike && (!done || srch.settled)) return;
    srch.sentLike = s;
    likeFound = { id: srch.id, items: songs };
    post('likeResults', { id: srch.id, done, items: songs.map((it, idx) => ({ title: it.title, subtitle: (it.paid ? 'SoundCloud Go+ only \u00b7 ' : '') + (it.subtitle || ''), art: it.art || null, explicit: !!it.explicit, liked: !!likeOf(it).liked, idx })) });
    if (done) srch.settled = true;
  };
  // A lookup (mode 'look', for a song another service cannot play) sends the same as a search,
  // under its own name, and the page steps back afterwards as it does for a like search.
  const answerOf = (mode) => (mode === 'like' ? 'likeResults' : mode === 'look' ? 'lookResults' : 'results');
  const send = (items, done) => {
    if (srch.mode === 'like') { sendMatches(items, done); return; }
    if (srch.mode === 'search') found = { id: srch.id, items };
    // link: the item's own address; the host keeps it only for songs (for the queue).
    post(answerOf(srch.mode), { id: srch.id, done, items: items.map((it, idx) => ({ kind: it.kind, title: it.title, subtitle: it.subtitle || '', art: it.art || null, explicit: !!it.explicit, link: it.href || null, paid: !!it.paid, idx })) });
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
    // A like list also changes when a row draws its like button, which sig() does not show;
    // sendMatches posts only a changed list.
    else if (srch.mode === 'like') send(items, srch.settled);
  };
  // A search can arrive before the site's own code runs, or before it has drawn its search box:
  // the latest one waits in `early` until the document is there, and is tried again for a while.
  let early = null;
  const searchLater = (a, mode, left) => {
    const me = early = { a, mode, left };
    const again = () => { if (early === me) { early = null; searchStart(a, mode, left); } };
    if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', again, { once: true }); else setTimeout(again, 300);
  };
  const searchStart = (a, mode, left = 20) => {
    if (!a || typeof a.q !== 'string') return;
    early = null;
    if (backing) { backing.next = { a, mode }; return; }
    if (document.readyState === 'loading') { searchLater(a, mode, left); return; }
    mode = mode || 'search';
    stopWatching();
    let before = '';
    try { before = sig(SVC.collect(null)); } catch (_) { before = ''; }
    srch = { id: a.id, q: a.q, mode, before, last: null, changed: 0, at: Date.now(), seen: 0, settled: false };
    // Where the page goes back to: nowhere after the user's own search, nor to a page that would
    // start a song by itself.
    const from = SVC.selfStarts && SVC.selfStarts() ? '' : location.href;
    try { SVC.search(a.q, mode); } catch (_) {
      if (left > 0) { srch = null; searchLater(a, mode, left - 1); return; }
      post(answerOf(mode), { id: a.id, error: 'This page cannot search right now' }); srch = null; return;
    }
    if (mode === 'search') likeFrom = null; else if (likeFrom === null) likeFrom = from;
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

  // ---- Add to Duetport's queue, from the site's own song rows ---------------------------------
  // One small button of ours, in its own closed shadow root on <html>, outside the site's
  // elements, so a re-render of the page cannot remove it. While the pointer is over a song row
  // it sits just left of the row's own trailing controls (like, menu), never over them. Pressing
  // it adds the row's song to Duetport's queue; it does nothing on the page itself.
  const ADD_SIZE = 26;
  // What the button adds to: the queue, or the mix the user is filling.
  let addTo = '';
  let addBtn = null;
  const addText = (done) => (done ? 'Added to ' : 'Add to ') + (addTo ? '"' + addTo + '" in Duetport' : 'Duetport queue');
  const setAddTo = (mix) => { addTo = String(mix).slice(0, 100); if (addBtn) { addBtn.title = addText(false); addBtn.setAttribute('aria-label', addBtn.title); } };
  let addHost = null, addRow = null, addInfo = null, addHide = 0, addTick = 0, addFlash = 0;
  const addSheet = () => {
    const sh = new CSSStyleSheet();
    sh.replaceSync(':host{all:initial}'
      + 'div{box-sizing:border-box;width:' + ADD_SIZE + 'px;height:' + ADD_SIZE + 'px;border-radius:50%;display:grid;place-items:center;cursor:pointer;'
      + 'background:#1c1c24;color:#efeef4;border:1px solid rgba(255,255,255,.22);box-shadow:0 2px 8px rgba(0,0,0,.45);transition:background .12s,transform .12s}'
      + 'div:hover{background:#2c2c38}div:active{transform:scale(.92)}div.done{background:#2f7d55;border-color:#6ee7a8}'
      + 'svg{width:15px;height:15px;display:block}');
    return sh;
  };
  const makeAdd = () => {
    addHost = document.createElement('div');
    const st = addHost.style;
    for (const [k, v] of [['position', 'fixed'], ['z-index', '2147483647'], ['left', '0'], ['top', '0'], ['width', ADD_SIZE + 'px'], ['height', ADD_SIZE + 'px'], ['margin', '0'], ['padding', '0'], ['display', 'none']]) st.setProperty(k, v, 'important');
    addHost.setAttribute('aria-hidden', 'false');
    const root = addHost.attachShadow({ mode: 'closed' });
    root.adoptedStyleSheets = [addSheet()];
    const b = document.createElement('div');
    b.setAttribute('role', 'button');
    b.tabIndex = 0;
    addBtn = b;
    setAddTo(addTo);
    const ns = 'http://www.w3.org/2000/svg';
    const svg = document.createElementNS(ns, 'svg');
    svg.setAttribute('viewBox', '0 0 24 24');
    const p = document.createElementNS(ns, 'path');
    p.setAttribute('d', 'M4 6h11M4 11h11M4 16h7M17 13v7M13.5 16.5h7');
    for (const [k, v] of [['fill', 'none'], ['stroke', 'currentColor'], ['stroke-width', '2'], ['stroke-linecap', 'round']]) p.setAttribute(k, v);
    svg.appendChild(p);
    b.appendChild(svg);
    root.appendChild(b);
    // Listeners on the host: clicks inside the shadow root arrive here, and the page's own
    // listeners further up never see them.
    const add = (e) => {
      e.preventDefault(); e.stopPropagation();
      if (!addInfo) return;
      post('queueAdd', { link: addInfo.link, title: addInfo.title, artist: addInfo.artist || '', art: addInfo.art || null });
      b.classList.add('done'); b.title = addText(true);
      clearTimeout(addFlash); addFlash = setTimeout(() => { b.classList.remove('done'); b.title = addText(false); }, 1200);
    };
    addHost.addEventListener('click', add);
    addHost.addEventListener('keydown', (e) => { if (e.key === 'Enter' || e.key === ' ') add(e); });
    for (const t of ['pointerdown', 'mousedown', 'pointerup', 'mouseup', 'dblclick', 'contextmenu']) addHost.addEventListener(t, (e) => e.stopPropagation());
    document.documentElement.appendChild(addHost);
  };
  const rowAt = (el) => { try { return SVC.rowAt(el); } catch (_) { return null; } };
  const hideAdd = () => {
    clearTimeout(addHide); addHide = 0;
    clearInterval(addTick); addTick = 0;
    addRow = null; addInfo = null;
    if (addHost) addHost.style.setProperty('display', 'none', 'important');
  };
  // In the rightmost free gap left of the row's own trailing controls (like, menu), on the
  // row's middle, top or bottom line: never over one of the row's buttons or links where such a
  // gap exists. Links count by their text, not their box (a column-wide link with short text
  // leaves room). Hidden when the row is gone or out of view.
  const ADD_GAP = 4;
  const textBox = (c) => {
    const b = c.getBoundingClientRect();
    if (c.tagName !== 'A') return b;
    try {
      const rg = document.createRange(); rg.selectNodeContents(c);
      const t = rg.getBoundingClientRect();
      if (t.width && t.height) return { left: Math.max(b.left, t.left), right: Math.min(b.right, t.right), top: Math.max(b.top, t.top), bottom: Math.min(b.bottom, t.bottom), width: 1, height: 1 };
    } catch (_) { /* the box then */ }
    return b;
  };
  const freeX = (r, top, boxes, edge) => {
    const lo = r.left + r.width * 0.3;
    const busy = boxes.filter((b) => b.bottom > top && b.top < top + ADD_SIZE);
    let x = edge - ADD_GAP - ADD_SIZE;
    for (let i = 0; i < 40 && x >= lo; i++) {
      const hit = busy.find((b) => b.right + ADD_GAP > x && b.left - ADD_GAP < x + ADD_SIZE);
      if (!hit) return x;
      x = hit.left - ADD_GAP - ADD_SIZE;
    }
    return null;
  };
  const placeAdd = () => {
    if (!addRow || !addRow.isConnected) { hideAdd(); return; }
    const r = addRow.getBoundingClientRect();
    if (r.height < 20 || r.bottom < 0 || r.top > innerHeight) { hideAdd(); return; }
    const boxes = [];
    let edge = r.right - ADD_GAP;
    for (const c of addRow.querySelectorAll('button, [role="button"], a, input, tp-yt-paper-icon-button')) {
      const b = c.getBoundingClientRect();
      // Skip what is not drawn and a link spanning the whole row.
      if (!b.width || !b.height || b.width > r.width * 0.6) continue;
      boxes.push(textBox(c));
      if (c.tagName !== 'A' && b.left > r.left + r.width * 0.55 && b.left < edge) edge = b.left;
    }
    const mid = r.top + (r.height - ADD_SIZE) / 2;
    let top = mid;
    let x = freeX(r, mid, boxes, edge);
    for (const t of [r.top + 3, r.bottom - 3 - ADD_SIZE]) {
      if (x !== null || r.height < ADD_SIZE + 12) break;
      x = freeX(r, t, boxes, edge);
      if (x !== null) top = t;
    }
    if (x === null) x = Math.max(r.left + r.width * 0.3, edge - ADD_GAP - ADD_SIZE);
    if (!addHost || !addHost.isConnected) makeAdd();
    addHost.style.setProperty('left', Math.round(x) + 'px', 'important');
    addHost.style.setProperty('top', Math.round(top) + 'px', 'important');
    addHost.style.setProperty('display', 'block', 'important');
  };
  if (SVC.rowAt) {
    document.addEventListener('pointerover', (e) => {
      if (addHost && e.target === addHost) { clearTimeout(addHide); addHide = 0; return; }
      const r = rowAt(e.target);
      if (r && r.link && r.title) {
        clearTimeout(addHide); addHide = 0;
        addInfo = r;
        if (addRow !== r.row) { addRow = r.row; placeAdd(); }
        // The site draws its own row controls a moment after the pointer arrives: place again.
        if (!addTick) addTick = setInterval(placeAdd, 400);
      } else if (addRow && !addHide) addHide = setTimeout(hideAdd, 250);
    }, true);
    addEventListener('scroll', () => { if (addRow) placeAdd(); }, true);
    // The pointer left the page (this runs before <html> exists, so listen on the document).
    document.addEventListener('pointerout', (e) => { if (!e.relatedTarget && addRow) hideAdd(); }, true);
  }

  // ---- Songs of a whole album or playlist page ----------------------------------------------
  // The sites draw or load a long list only as it is scrolled. So: take the rows there are, move
  // the list on, wait for new ones, and put the page back where it was. A list that keeps the rows
  // it has drawn (no `at`) goes straight to its end; one that drops them goes by most of a screen.
  const PAGE_MAX = 200;
  const sleep = (ms) => new Promise((r) => { setTimeout(r, ms); });
  const PAGE_MS = 45000;
  const scrollerOf = (el) => {
    for (let p = el.parentElement; p && p !== document.body && p !== document.documentElement; p = p.parentElement) {
      if (p.scrollHeight > p.clientHeight + 4 && /auto|scroll/.test(getComputedStyle(p).overflowY)) return p;
    }
    return document.scrollingElement;
  };
  const listPage = () => { try { return (SVC.listPage && SVC.listPage()) || null; } catch (_) { return null; } };
  const readPage = async (progress, stop) => {
    const page = listPage();
    if (!page) return null;
    const here = location.href;
    const started = Date.now();
    const got = new Map(); // link -> { at, song }
    const seen = new Set(); // places in the list looked at, songs or not
    let n = 0;
    const take = () => {
      let last = null;
      for (const row of page.rows()) {
        last = row;
        const s = rowAt(row);
        const at = page.at ? page.at(row) : null;
        if (at !== null) seen.add(at);
        if (s && s.link && s.title && !got.has(s.link)) got.set(s.link, { at: at === null ? n++ : at, song: { link: s.link, title: s.title, artist: s.artist || '', art: s.art || null } });
      }
      return last;
    };
    let last = take();
    if (!last) return null;
    const sc = scrollerOf(last);
    const back = sc.scrollTop;
    const size = () => got.size + ':' + seen.size + ':' + page.rows().length + ':' + sc.scrollHeight;
    try {
      sc.scrollTop = 0;
      await sleep(80);
      take();
      let idle = 0;
      while (got.size < PAGE_MAX && Date.now() - started < PAGE_MS && !(stop && stop())) {
        if (location.href !== here) return null; // the user moved on
        const before = size();
        // The list ends before the page does (suggestions, comments): never past its last row.
        last = take() || last;
        const end = last.getBoundingClientRect().bottom - sc.clientHeight + 80;
        const was = sc.scrollTop;
        sc.scrollTop = was + (page.at ? Math.min(sc.clientHeight * 0.8, Math.max(end, 0)) : Math.max(end, 0));
        const moved = Math.abs(sc.scrollTop - was) > 2;
        for (let i = 0; i < (moved ? 4 : 10); i++) { await sleep(60); take(); if (size() !== before) break; }
        if (progress) progress(got.size, page.total);
        if (size() !== before || moved) idle = 0; else idle++;
        if (idle >= 3 || (page.total && !page.at && page.rows().length >= page.total && !moved)) break;
      }
    } finally { sc.scrollTop = back; }
    const songs = Array.from(got.values()).sort((a, b) => a.at - b.at).slice(0, PAGE_MAX).map((x) => x.song);
    const listed = page.at ? Math.max(0, seen.size - 1) : page.rows().length;
    return { title: page.title, total: page.total || listed, songs, listed, cut: Date.now() - started >= PAGE_MS, ms: Date.now() - started };
  };

  // From the app: is this page an album or playlist; read all its songs; stop reading.
  // A page still loading is looked at again for a few seconds.
  let infoTimer = 0;
  const sendPageInfo = (left) => {
    clearTimeout(infoTimer);
    const p = listPage();
    const ok = !!(p && p.rows().length);
    if (ok || left === 8) post('listPage', ok ? { title: p.title, total: p.total } : null);
    if (!ok && left) infoTimer = setTimeout(() => sendPageInfo(left - 1), 500);
  };
  let readId = 0;
  const sendPageSongs = async (id) => {
    readId = id;
    let told = -1;
    let at = 0;
    let r = null;
    try { r = await readPage((n) => { if (readId === id && (n !== told || Date.now() - at > 1000)) { told = n; at = Date.now(); post('pageProgress', { id, count: n }); } }, () => readId !== id); } catch (_) { /* page changed */ }
    if (readId !== id) return;
    readId = 0;
    post('pageSongs', Object.assign({ id }, r || { title: '', total: null, songs: [] }));
  };

  // ---- Lyrics -------------------------------------------------------------------------------
  // Only while Duetport's lyrics panel is open and this page plays: open the site's own lyrics
  // and send the host what they list, for the song they belong to. When the panel closes, the
  // site's lyrics close again if they were opened from here.
  const LY_SETTLE_MS = 1200; // the site's button can still say 'off' for the last song this long
  const LY_PRESS_MS = 600; // pressed sooner after a song change, it can bring the last song's words
  const LY_STALE_MS = 5000; // the last song's very words: taken for this one only after this long
  let lyOn = false;
  let lyTimer = 0;
  let lySong = '';
  let lySince = 0;
  let lyPressAt = 0;
  let lyAtPress = ''; // the words on the page when it was pressed
  let lyOld = ''; // the words on the page when the song changed
  let lyOpened = false; // opened from here, so closed from here
  let lySent = '';
  let lySentAt = 0;
  let lySeen = { song: '', words: '', starts: [] };
  let lyClose = 0;
  const lyRead = () => {
    const r = SVC.lyrics.read();
    const words = r && r.lines.some((l) => l.text) ? JSON.stringify(r.lines) : '';
    return { r, words };
  };
  const lySend = (key, data) => {
    if (lySent === key) return;
    const m = ms.metadata;
    lySent = key; lySentAt = Date.now();
    post('lyrics', Object.assign({ title: m.title, artist: m.artist }, data));
  };
  const lyBusy = () => !!(SVC.lyrics.busy && SVC.lyrics.busy());
  const lyTick = () => {
    if (!lyOn || !SVC.lyrics || !ms) return;
    const m = ms.metadata;
    if (!m || !m.title || lastAd || adNow()) return;
    const now = Date.now();
    const song = m.title + '\u001f' + m.artist;
    if (song !== lySong) {
      lySong = song; lySince = song === songKey && songAt ? songAt : now; lySent = '';
      try { lyOld = lyRead().words; } catch (_) { lyOld = ''; }
    }
    try {
      const st = SVC.lyrics.state();
      if (st === 'signin') { lySend('signin', { state: 'signin' }); return; }
      if (st === 'off') { if (now - lySince >= LY_SETTLE_MS) lySend('none', { state: 'none' }); return; }
      if (st === 'closed') {
        // Sent already (the user closed them in the page): leave them closed for this song.
        if (lySent || lyBusy() || now - lyPressAt < 1500 || now - lySince < LY_PRESS_MS) return;
        lyPressAt = now; lyAtPress = lyRead().words; lyOpened = true;
        SVC.lyrics.press(true);
        return;
      }
      if (st !== 'open') return;
      const { r, words } = lyRead();
      if (!words) return;
      if ((words === lyOld || (words === lySeen.words && song !== lySeen.song)) && now - lySince < LY_STALE_MS) return;
      if (words === lyAtPress && now - lyPressAt < 1500) return;
      lySeen = { song, words, starts: r.lines.map((l) => l.start) };
      lySend(words, { state: 'lines', lines: r.lines, credit: r.credit || '', jump: canSeek() });
    } catch (_) { /* page changed under us */ }
  };
  const lyCloseNow = () => { try { if (SVC.lyrics.isOpen() && !lyBusy()) SVC.lyrics.press(false); } catch (_) { /* page changed */ } };
  const setLyrics = (on) => {
    if (!SVC.lyrics || lyOn === on) return;
    lyOn = on;
    clearInterval(lyTimer); clearInterval(lyClose);
    if (on) {
      // Asked again before they had closed: they are still ours to close.
      try { lyOpened = lyOpened && SVC.lyrics.isOpen(); } catch (_) { lyOpened = false; }
      lySong = ''; lySent = ''; lyPressAt = 0; lyAtPress = '';
      lyTimer = setInterval(lyTick, 250);
      lyTick();
    } else if (lyOpened) {
      lyCloseNow();
      // A step back that is still to come (a song just started) can bring them up once more, and
      // while the site's button is off (a song without lyrics) it takes no press: look again, until
      // they are closed or the user is busy in the page.
      const t0 = Date.now();
      lyClose = setInterval(() => {
        let open = false;
        try { open = SVC.lyrics.isOpen(); } catch (_) { /* page changed */ }
        if (lastInput > t0 || (!open && Date.now() - t0 > 6000)) { clearInterval(lyClose); lyOpened = false; return; }
        lyCloseNow();
      }, 500);
    }
  };
  // The host still waits: look now (this page's own timers may be slowed down), and say it again
  // if it was said a moment ago.
  const lyPoll = () => { if (lySent && Date.now() - lySentAt > 800) lySent = ''; lyTick(); };
  const lyJumpTo = (i) => {
    if (!lyOn || !SVC.lyrics || lySong !== lySeen.song) return;
    const secs = lySeen.starts[i];
    if (secs != null) seekTo(secs);
  };

  // A jump within the song: the page's own seek handler, else the site's own slider. Never in an ad.
  const seekTo = (secs) => {
    if (!(secs >= 0) || lastAd || adNow()) return;
    const h = handlers.seekto;
    try {
      if (typeof h === 'function') h({ action: 'seekto', seekTime: secs });
      else if (canSeek()) SVC.seek(secs);
    } catch (_) { /* page changed under us */ }
  };

  // ---- Commands from the host -----------------------------------------------------------------
  const call = (action) => {
    const h = handlers[action];
    if (typeof h === 'function') { try { h({ action }); return true; } catch (_) { return false; } }
    return false;
  };
  const playing = () => !!(main && !main.paused && !main.ended);
  SVC.playing = playing;
  SVC.media = () => main;
  // The page offers no Play for this song (a paid account's only).
  SVC.cannotPlay = (link) => post('cannotPlay', { link });
  SVC.touchedAt = () => lastInput;
  const cmd = (name, arg) => {
    if (SVC.dropPlay && /^(pause|toggle|next|previous|pick|openPick)$/.test(name)) SVC.dropPlay();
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
      case 'openPick': openPick(arg); break;
      case 'like': likePlaying(); break;
      case 'likeSearch': searchStart(arg, 'like'); break;
      case 'lookSearch': searchStart(arg, 'look'); break;
      case 'likePick': likePick(arg); break;
      case 'likePoll': likePoll(); break;
      case 'likeEnd': case 'lookEnd': likeEnd(); break;
      case 'volume': if (arg) setLevel(arg.v); break;
      case 'lyrics': setLyrics(!!(arg && arg.on)); break;
      case 'lyricsPoll': lyPoll(); break;
      case 'lyricJump': if (arg && Number.isInteger(arg.i)) lyJumpTo(arg.i); break;
      case 'hold': setHold(arg && arg.on); break;
      case 'pageInfo': sendPageInfo(8); break;
      case 'readPage': if (arg) sendPageSongs(arg.id); break;
      case 'readStop': readId = 0; break;
      case 'addTo': setAddTo((arg && arg.mix) || ''); break;
      case 'seek': if (arg) seekTo(Number(arg.t)); break;
      // The user pressed Skip ad: press the site's own Skip button, only if it is up right now.
      case 'skipAd': { const b = lastAd && skipButton(); if (b) b.click(); break; }
      case 'skipPoint': pointAtSkip(!(arg && arg.focus === false)); break;
      case 'skipSlot': skipSlot(arg); break;
      // Play a track again from its own link (Jump back in).
      case 'open': if (arg && typeof arg.link === 'string' && SVC.play) startTrack(arg.link); break;
      case 'resend':
        lastMeta = ''; lastActions = ''; lastAd = null; lastSkip = null; lastSpot = null; lastSigned = undefined; lastPicks = ''; lastLiked = undefined;
        sendMeta(); sendActions(); sendPlayback(true); checkAd(); checkAccount(); checkLiked(); applyTheme();
        break;
    }
  };
  // meter(): for tests, the sound going into the boost and coming out of it, each as
  // [rms, peak] over the last 2048 samples. Its taps are added on the first call and change
  // nothing that is heard.
  const meter = () => boosts.map((b) => {
    if (!b.meters) {
      const pre = b.ctx.createAnalyser(), gained = b.ctx.createAnalyser(), limited = b.ctx.createAnalyser();
      [pre, gained, limited].forEach((n) => { n.fftSize = 2048; ours.add(n); });
      b.inputs.forEach((n) => origConnect.call(n, pre));
      origConnect.call(b.gain, gained);
      origConnect.call(b.limit, limited);
      b.meters = { pre, gained, limited, buf: new Float32Array(2048) };
    }
    const m = b.meters;
    const lv = (n) => { n.getFloatTimeDomainData(m.buf); let q = 0, top = 0; for (const x of m.buf) { q += x * x; top = Math.max(top, Math.abs(x)); } return [+Math.sqrt(q / m.buf.length).toFixed(4), +top.toFixed(3)]; };
    return { gain: +b.gain.gain.value.toFixed(3), limited: b.limited, pre: lv(m.pre), post: lv(b.limited ? m.limited : m.gained) };
  });
  // sound(el): read only, for the self-test: our level, what the site set, what actually plays.
  const sound = (el) => ({
    level, site: el ? el.volume : null, played: el && VOL ? VOL.get.call(el) : null,
    boost: boosts.map((b) => +b.gain.gain.value.toFixed(3)), limited: boosts.some((b) => b.limited),
    routed: el ? routed.has(el) : null, siteRouted: el ? siteRouted.has(el) : null, ctx: ownCtx ? ownCtx.state : null,
  });
  Object.defineProperty(window, '__duetport', { value: Object.freeze({ cmd, sound, meter }) });

  post('ready', { url: location.origin + location.pathname });
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', applyTheme, { once: true });
  else applyTheme();
})
