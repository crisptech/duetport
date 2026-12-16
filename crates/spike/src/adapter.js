// Duetport spike adapter. Injected at document start into every frame; acts only in the
// top frame of the expected host. Reads the page's own Media Session data and media
// elements and reports them to the host over IPC. No DOM writes, no innerHTML, no eval.
(function (CFG) {
  'use strict';
  if (window.top !== window) return;
  if (!CFG.hosts.includes(location.hostname)) return;
  if (window.__duetport) return;

  const post = (type, data) => {
    try {
      window.ipc.postMessage(JSON.stringify({ svc: CFG.svc, type, data }));
    } catch (_) { /* ipc not ready */ }
  };

  const clip = (s, n) => (typeof s === 'string' && s.length > n ? s.slice(0, n) + '...' : s);

  // ---- Media Session ----------------------------------------------------------------
  const ms = navigator.mediaSession;
  const MSP = window.MediaSession && MediaSession.prototype;
  const handlers = Object.create(null);
  let position = null;

  const metaOf = (md) => md ? {
    title: md.title || '',
    artist: md.artist || '',
    album: md.album || '',
    artwork: Array.from(md.artwork || []).map((a) => ({ src: clip(a.src, 300), sizes: a.sizes || '' })),
  } : null;

  let lastMetaJson = '';
  const sendMeta = () => {
    const m = metaOf(ms && ms.metadata);
    const j = JSON.stringify(m);
    if (j !== lastMetaJson) {
      lastMetaJson = j;
      post('meta', Object.assign({ mediaDuration: media ? media.duration : null }, m));
    }
  };

  if (MSP) {
    const origSet = MSP.setActionHandler;
    MSP.setActionHandler = function (action, handler) {
      if (this === ms) {
        handlers[action] = handler || null;
        post('action', { action, set: !!handler });
      }
      return origSet.call(this, action, handler);
    };

    const mdDesc = Object.getOwnPropertyDescriptor(MSP, 'metadata');
    if (mdDesc && mdDesc.set) {
      Object.defineProperty(MSP, 'metadata', {
        configurable: true,
        enumerable: mdDesc.enumerable,
        get() { return mdDesc.get.call(this); },
        set(v) { mdDesc.set.call(this, v); if (this === ms) queueMicrotask(sendMeta); },
      });
    }

    const psDesc = Object.getOwnPropertyDescriptor(MSP, 'playbackState');
    if (psDesc && psDesc.set) {
      Object.defineProperty(MSP, 'playbackState', {
        configurable: true,
        enumerable: psDesc.enumerable,
        get() { return psDesc.get.call(this); },
        set(v) {
          const before = psDesc.get.call(this);
          psDesc.set.call(this, v);
          if (this === ms && before !== v) post('state', { playbackState: v });
        },
      });
    }

    const origPos = MSP.setPositionState;
    let lastPosPost = 0;
    MSP.setPositionState = function (st) {
      if (this === ms && st) {
        position = { duration: st.duration, position: st.position, rate: st.playbackRate, at: Date.now() };
        const now = Date.now();
        if (now - lastPosPost > 10000) { lastPosPost = now; post('posState', position); }
      }
      return origPos.apply(this, arguments);
    };
  }

  // ---- Media elements -----------------------------------------------------------------
  let media = null;
  const seen = new WeakSet();
  let lastTimePost = 0;
  const watch = (el) => {
    media = el;
    if (seen.has(el)) return;
    seen.add(el);
    const info = () => ({ tag: el.tagName, t: el.currentTime, d: el.duration, paused: el.paused, muted: el.muted, vol: el.volume, eme: !!el.mediaKeys });
    for (const ev of ['play', 'playing', 'pause', 'ended', 'durationchange', 'encrypted', 'waitingforkey', 'error', 'stalled']) {
      el.addEventListener(ev, () => {
        media = el;
        const d = info();
        if (ev === 'error' && el.error) d.err = { code: el.error.code, msg: el.error.message };
        post('media', Object.assign({ ev }, d));
      });
    }
    el.addEventListener('timeupdate', () => {
      const now = Date.now();
      if (now - lastTimePost > 10000) { lastTimePost = now; post('time', info()); }
    });
    post('mediaFound', info());
  };
  const HMP = HTMLMediaElement.prototype;
  const origPlay = HMP.play;
  HMP.play = function () { watch(this); return origPlay.apply(this, arguments); };
  document.addEventListener('play', (e) => { if (e.target instanceof HTMLMediaElement) watch(e.target); }, true);

  // ---- DRM ----------------------------------------------------------------------------
  const NP = Navigator.prototype;
  const origRmksa = NP.requestMediaKeySystemAccess;
  if (origRmksa) {
    NP.requestMediaKeySystemAccess = function (keySystem, configs) {
      const p = origRmksa.apply(this, arguments);
      p.then(
        (a) => {
          const c = a.getConfiguration();
          post('drm', {
            keySystem, ok: true,
            audio: (c.audioCapabilities || []).map((x) => x.contentType + ' ' + (x.robustness || '')),
            video: (c.videoCapabilities || []).map((x) => x.contentType + ' ' + (x.robustness || '')),
          });
        },
        (e) => post('drm', { keySystem, ok: false, error: String((e && e.message) || e), asked: clip(JSON.stringify(configs), 400) }),
      );
      return p;
    };
  }

  // Which key system actually gets used for playback (not just probed).
  if (window.MediaKeySystemAccess) {
    const origCreate = MediaKeySystemAccess.prototype.createMediaKeys;
    MediaKeySystemAccess.prototype.createMediaKeys = function () {
      const ks = this.keySystem;
      const p = origCreate.apply(this, arguments);
      p.then(() => post('drmUse', { step: 'createMediaKeys', keySystem: ks, ok: true }),
        (e) => post('drmUse', { step: 'createMediaKeys', keySystem: ks, ok: false, error: String((e && e.message) || e) }));
      return p;
    };
  }
  const origSetKeys = HMP.setMediaKeys;
  if (origSetKeys) {
    HMP.setMediaKeys = function (mk) {
      watch(this);
      const p = origSetKeys.apply(this, arguments);
      p.then(() => post('drmUse', { step: 'setMediaKeys', tag: this.tagName, attached: !!mk }),
        (e) => post('drmUse', { step: 'setMediaKeys', ok: false, error: String((e && e.message) || e) }));
      return p;
    };
  }
  if (window.MediaKeySession) {
    const origGen = MediaKeySession.prototype.generateRequest;
    MediaKeySession.prototype.generateRequest = function (initDataType) {
      const p = origGen.apply(this, arguments);
      p.then(() => post('drmUse', { step: 'licenseRequest', initDataType, ok: true }),
        (e) => post('drmUse', { step: 'licenseRequest', initDataType, ok: false, error: String((e && e.message) || e) }));
      return p;
    };
  }

  const probeDrm = async () => {
    const systems = ['com.widevine.alpha', 'com.microsoft.playready', 'com.microsoft.playready.recommendation', 'org.w3.clearkey'];
    const cfg = [{
      initDataTypes: ['cenc'],
      audioCapabilities: [{ contentType: 'audio/mp4; codecs="mp4a.40.2"' }, { contentType: 'audio/webm; codecs="opus"' }],
    }];
    const out = {};
    for (const ks of systems) {
      try { await origRmksa.call(navigator, ks, cfg); out[ks] = 'ok'; }
      catch (e) { out[ks] = 'no: ' + String((e && e.message) || e); }
    }
    post('drmProbe', out);
  };

  // ---- Throttling / visibility --------------------------------------------------------
  let lastBeat = Date.now();
  let maxGap = 0;
  setInterval(() => {
    const now = Date.now();
    maxGap = Math.max(maxGap, now - lastBeat);
    lastBeat = now;
  }, 1000);
  setInterval(() => {
    post('beat', {
      maxGapMs: maxGap,
      vis: document.visibilityState,
      playbackState: ms ? ms.playbackState : null,
      pos: media ? Math.round(media.currentTime) : null,
      paused: media ? media.paused : null,
      hints: adHints(),
    });
    maxGap = 0;
    sendMeta();
  }, 30000);
  document.addEventListener('visibilitychange', () => post('visibility', { vis: document.visibilityState }));

  // Ad hints: read-only probes, logged so the spike can record what an ad looks like.
  const adHints = () => {
    const h = {};
    if (CFG.svc === 'ytm') {
      h.adShowing = !!document.querySelector('.ad-showing');
      h.adBadge = !!document.querySelector('.ytp-ad-simple-ad-badge, .ytp-ad-text, .ytp-ad-preview-container');
    } else {
      const w = document.querySelector('[data-testid="now-playing-widget"]');
      h.widget = w ? clip(w.getAttribute('aria-label') || '', 120) : null;
      h.adLink = !!document.querySelector('[data-testid="context-item-info-ad-title"], [data-testid="ad-link"], [data-testid="advertisement"]');
    }
    return h;
  };
  // Signed-in probe: read-only, logged a few times after load for the restart check.
  const account = () => (CFG.svc === 'ytm'
    ? { signInButton: !!document.querySelector('a.sign-in-link, a[href*="ServiceLogin"]'),
        avatar: !!document.querySelector('ytmusic-settings-button img, ytmusic-settings-button yt-img-shadow') }
    : { loginButton: !!document.querySelector('[data-testid="login-button"]'),
        userWidget: !!document.querySelector('[data-testid="user-widget-link"]') });
  for (const ms of [5000, 15000]) setTimeout(() => post('account', account()), ms);

  setInterval(() => {
    const j = JSON.stringify(adHints());
    if (j !== adHints.last) { adHints.last = j; post('adHints', JSON.parse(j)); }
  }, 2000);

  // ---- Commands from the host ---------------------------------------------------------
  const call = (action) => {
    const h = handlers[action];
    if (typeof h === 'function') { h({ action }); return 'handler'; }
    return null;
  };
  const isPlaying = () => (ms && ms.playbackState === 'playing') || (media && !media.paused);
  const cmd = (name) => {
    let via = null;
    switch (name) {
      case 'play': via = call('play') || (media && (media.play(), 'element')); break;
      case 'pause': via = call('pause') || (media && (media.pause(), 'element')); break;
      case 'toggle': return cmd(isPlaying() ? 'pause' : 'play');
      case 'next': via = call('nexttrack'); break;
      case 'previous': via = call('previoustrack'); break;
      case 'probeDrm': probeDrm(); via = 'probe'; break;
      case 'snapshot':
        post('snapshot', {
          meta: metaOf(ms && ms.metadata),
          playbackState: ms ? ms.playbackState : null,
          handlers: Object.keys(handlers).filter((k) => handlers[k]),
          position,
          media: media ? { t: media.currentTime, d: media.duration, paused: media.paused, eme: !!media.mediaKeys } : null,
          vis: document.visibilityState,
          ua: navigator.userAgent,
          hints: adHints(),
        });
        via = 'snapshot';
        break;
    }
    post('cmd', { name, via: via || 'none' });
    return via;
  };

  Object.defineProperty(window, '__duetport', { value: Object.freeze({ cmd }) });
  post('ready', { url: location.origin + location.pathname, ua: navigator.userAgent });
})
