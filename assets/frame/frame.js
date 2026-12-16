// Duetport frame: sidebar, now-playing bar and settings. State comes from the host through
// window.dp.update(state); clicks go back as small JSON commands. Text is set with textContent only.
(function () {
  'use strict';
  const $ = (id) => document.getElementById(id);
  const post = (o) => { try { window.ipc.postMessage(JSON.stringify(o)); } catch (_) { /* not ready */ } };
  let S = null;
  let posAt = 0;
  let fetching = false;

  const fmt = (s) => {
    if (s == null || !isFinite(s)) return '0:00';
    s = Math.max(0, Math.floor(s));
    const h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), sec = s % 60;
    return (h ? h + ':' + String(m).padStart(2, '0') : m) + ':' + String(sec).padStart(2, '0');
  };

  const label = { ytm: 'YouTube Music', spotify: 'Spotify' };

  function render() {
    if (!S) return;
    document.querySelectorAll('.svc').forEach((b) => {
      const k = b.dataset.svc;
      b.classList.toggle('active', S.shown === k && !S.settingsOpen);
      b.classList.toggle('playing', !!(S[k] && S[k].playing));
    });
    document.querySelectorAll('.mute').forEach((b) => {
      const st = S[b.dataset.svc];
      b.classList.toggle('muted', !!st.userMuted);
      b.classList.toggle('admuted', !st.userMuted && st.muted);
      b.title = (st.userMuted ? 'Unmute ' : 'Mute ') + label[b.dataset.svc] + (!st.userMuted && st.muted ? ' (muted during an ad)' : '');
      b.setAttribute('aria-label', b.title);
      b.setAttribute('aria-pressed', st.userMuted ? 'true' : 'false');
    });

    const np = S.nowPlaying;
    const art = $('art');
    if (np) {
      $('title').textContent = np.title || (np.inAd ? 'Advertisement' : label[np.svc]);
      $('sub').textContent = [np.artist, 'on ' + np.label].filter(Boolean).join(' · ');
      if (np.artwork) { if (art.getAttribute('src') !== np.artwork) art.src = np.artwork; art.hidden = false; } else { art.hidden = true; art.removeAttribute('src'); }
      $('ad-badge').hidden = !np.inAd;
      // SVG elements ignore the .hidden property; only the attribute works on them.
      $('ico-play').toggleAttribute('hidden', !!np.playing);
      $('ico-pause').toggleAttribute('hidden', !np.playing);
      $('play').title = np.playing ? 'Pause' : 'Play';
      $('play').disabled = false;
      $('next').disabled = !np.canNext;
      $('prev').disabled = !np.canPrevious;
    } else {
      $('title').textContent = 'Nothing playing';
      $('sub').textContent = S[S.shown] && S[S.shown].loaded ? 'Play something in ' + label[S.shown] : 'Loading ' + label[S.shown];
      art.hidden = true;
      $('ad-badge').hidden = true;
      $('ico-play').toggleAttribute('hidden', false); $('ico-pause').toggleAttribute('hidden', true);
      $('play').disabled = false; $('next').disabled = true; $('prev').disabled = true;
    }
    posAt = performance.now();
    tick();

    $('settings').hidden = !S.settingsOpen;
    $('placeholder').hidden = !!S.settingsOpen;
    $('placeholder-text').textContent = 'Loading ' + label[S.shown];
    document.querySelectorAll('[data-setting]').forEach((i) => { i.checked = !!S.settings[i.dataset.setting]; });
    $('version').textContent = S.version;
    const up = $('update-btn');
    up.hidden = !S.update;
    if (S.update) up.title = 'Duetport ' + S.update.version + ' is out. Opens the release page.';

    if (S.updateDue && !fetching) checkUpdate();
  }

  function tick() {
    const np = S && S.nowPlaying;
    let p = np ? np.position : null;
    const d = np ? np.duration : null;
    if (np && np.playing && p != null) p += (performance.now() - posAt) / 1000;
    if (p != null && d != null) p = Math.min(p, d);
    $('pos').textContent = fmt(p);
    $('dur').textContent = fmt(d);
    $('fill').style.width = (p != null && d ? Math.min(100, (p / d) * 100) : 0) + '%';
  }
  setInterval(() => { if (S && S.nowPlaying && S.nowPlaying.playing) tick(); }, 500);

  async function checkUpdate() {
    fetching = true;
    let body = '';
    try {
      const r = await fetch(S.updateApi, { headers: { Accept: 'application/vnd.github+json' }, cache: 'no-store', credentials: 'omit' });
      body = await r.text();
    } catch (e) { body = ''; }
    post({ cmd: 'updateResult', body });
    fetching = false;
  }

  document.querySelectorAll('.svc').forEach((b) => b.addEventListener('click', () => post({ cmd: 'show', svc: b.dataset.svc })));
  document.querySelectorAll('.mute').forEach((b) => b.addEventListener('click', () => post({ cmd: 'mute', svc: b.dataset.svc })));
  document.querySelectorAll('[data-setting]').forEach((i) => i.addEventListener('change', () => post({ cmd: 'setting', name: i.dataset.setting, value: i.checked })));
  document.querySelectorAll('[data-home]').forEach((b) => b.addEventListener('click', () => post({ cmd: 'home', svc: b.dataset.home })));
  $('play').addEventListener('click', () => post({ cmd: 'toggle' }));
  $('next').addEventListener('click', () => post({ cmd: 'next' }));
  $('prev').addEventListener('click', () => post({ cmd: 'previous' }));
  $('settings-btn').addEventListener('click', () => post({ cmd: 'settings', open: !(S && S.settingsOpen) }));
  $('settings-close').addEventListener('click', () => post({ cmd: 'settings', open: false }));
  $('mini-btn').addEventListener('click', () => post({ cmd: 'mini', open: !(S && S.miniOpen) }));
  $('update-btn').addEventListener('click', () => post({ cmd: 'openUpdate' }));
  document.addEventListener('contextmenu', (e) => e.preventDefault());
  document.addEventListener('keydown', (e) => {
    if (e.key === 'Escape' && S && S.settingsOpen) post({ cmd: 'settings', open: false });
  });

  window.dp = Object.freeze({ update(state) { S = state; render(); } });
  post({ cmd: 'ready' });
})();
