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
      b.classList.toggle('active', S.shown === k && !S.settingsOpen && !S.searchOpen);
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
    $('settings-btn').classList.toggle('active', !!S.settingsOpen);
    setSearchOpen(!!S.searchOpen);
    $('placeholder').hidden = !!(S.settingsOpen || S.searchOpen);
    $('placeholder-text').textContent = 'Loading ' + label[S.shown];
    document.querySelectorAll('[data-setting]').forEach((i) => { i.checked = !!S.settings[i.dataset.setting]; });
    $('version').textContent = S.version;
    const up = $('update-btn');
    up.hidden = !S.update;
    if (S.update) up.title = 'Duetport ' + S.update.version + ' is out. Opens the release page.';

    if (S.updateDue && !fetching) checkUpdate();
  }

  // ---- search ----------------------------------------------------------------------------------
  let R = null;
  let searchShown = false;
  function setSearchOpen(open) {
    $('search').hidden = !open;
    $('search-btn').classList.toggle('active', open);
    if (open && !searchShown) { const q = $('q'); q.focus(); q.select(); }
    searchShown = open;
  }

  const count = (n) => n + (n === 1 ? ' result' : ' results');
  const status = (side) => {
    // Searching again for newer text: the count of what is still shown, with the spinner.
    if (side.busy && side.items.length) return count(side.items.length);
    switch (side.status) {
      case 'searching': return 'Searching';
      case 'partial': return count(side.items.length) + ' so far';
      case 'done': return count(side.items.length) + (side.ms != null ? ' in ' + (side.ms / 1000).toFixed(1) + ' s' : '');
      case 'empty': return 'Nothing found';
      case 'failed': return side.error || 'Search failed';
      default: return '';
    }
  };

  function hitButton(svc, id, h) {
    const b = document.createElement('button');
    b.className = 'hit';
    b.type = 'button';
    const pic = document.createElement('span');
    pic.className = 'pic' + (h.kind === 'artist' || h.kind === 'profile' ? ' round' : '');
    if (h.art) { const img = document.createElement('img'); img.alt = ''; img.loading = 'lazy'; img.src = h.art; pic.appendChild(img); }
    const txt = document.createElement('span');
    txt.className = 'txt';
    const t = document.createElement('span'); t.className = 't'; t.textContent = h.title;
    // Some services repeat the kind as the subtitle ("Artist"); say it once.
    const sub = (h.subtitle || '').split(' · ').filter((p) => p && p.toLowerCase() !== (h.label || '').toLowerCase());
    const s = document.createElement('span'); s.className = 's';
    if (h.explicit) { const e = document.createElement('span'); e.className = 'e'; e.textContent = 'E'; e.title = 'Explicit'; s.appendChild(e); }
    s.appendChild(document.createTextNode([h.label].concat(sub).filter(Boolean).join(' · ')));
    txt.append(t, s);
    b.append(pic, txt);
    const verb = h.kind === 'song' || h.kind === 'video' || h.kind === 'episode' ? 'Play ' : 'Open ';
    b.title = verb + (h.explicit ? 'explicit ' : '') + (h.label ? h.label.toLowerCase() + ' ' : '') + '"' + h.title + '" in ' + label[svc];
    b.setAttribute('aria-label', b.title);
    b.addEventListener('click', () => post({ cmd: 'pick', svc, id, idx: h.idx }));
    const li = document.createElement('li');
    li.appendChild(b);
    return li;
  }

  function renderSearch() {
    if (!R) return;
    if (document.activeElement !== $('q') && $('q').value !== R.query) $('q').value = R.query;
    $('search-hint').hidden = !!R.query;
    const now = R.query.toLowerCase();
    document.querySelectorAll('#search .col').forEach((col) => {
      const svc = col.dataset.svc;
      const side = R[svc];
      col.classList.toggle('busy', side.busy || side.status === 'partial');
      col.querySelector('.status').textContent = status(side);
      col.dataset.query = side.query;
      // Results stay up while that service catches up with the typing. They are dimmed only
      // when they no longer match the start of what is typed (text was deleted or changed).
      col.classList.toggle('stale', !!side.items.length && !now.startsWith(side.query.toLowerCase()));
      // Redraw only when the list itself changed, so artwork does not flicker.
      const hits = col.querySelector('.hits');
      const key = side.id + ' ' + JSON.stringify(side.items);
      if (hits.dataset.key !== key) {
        hits.dataset.key = key;
        hits.replaceChildren(...side.items.map((h) => hitButton(svc, side.id, h)));
      }
    });
  }

  // Live search: while you type, both services keep searching for what is typed so far (at most
  // once every LIVE_EVERY_MS; a service busy with an earlier search gets the newest text as soon
  // as that one shows results). When typing pauses for PAUSE_MS, or on Enter, the text goes out
  // at once, replacing any older search still running.
  const LIVE_EVERY_MS = 350;
  const PAUSE_MS = 300;
  let sent = '';
  let sentAt = 0;
  let typing = 0;
  let pause = 0;
  const cleaned = () => $('q').value.replace(/\s+/g, ' ').trim();
  function runSearch() {
    clearTimeout(typing);
    typing = 0;
    const q = cleaned();
    if (q.length < 2 || q === sent) return;
    sent = q;
    sentAt = Date.now();
    post({ cmd: 'search', q });
  }
  function searchNow() {
    clearTimeout(typing);
    clearTimeout(pause);
    typing = 0;
    const q = cleaned();
    // The app leaves a service alone that is already on this exact text.
    if (!q) return;
    sent = q;
    sentAt = Date.now();
    post({ cmd: 'searchNow', q });
  }
  function typed() {
    clearTimeout(pause);
    pause = setTimeout(searchNow, PAUSE_MS);
    if (typing) return; // a search for the latest text is already due
    typing = setTimeout(runSearch, Math.max(0, sentAt + LIVE_EVERY_MS - Date.now()));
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
  $('search-btn').addEventListener('click', () => post({ cmd: 'searchPanel', open: !(S && S.searchOpen) }));
  $('search-close').addEventListener('click', () => post({ cmd: 'searchPanel', open: false }));
  $('search-form').addEventListener('submit', (e) => {
    e.preventDefault();
    searchNow();
  });
  $('q').addEventListener('input', typed);
  document.addEventListener('contextmenu', (e) => { if (e.target !== $('q')) e.preventDefault(); });
  document.addEventListener('keydown', (e) => {
    if (e.ctrlKey && !e.altKey && !e.shiftKey && (e.key === 'k' || e.key === 'K')) {
      e.preventDefault();
      if (S && S.searchOpen) { $('q').focus(); $('q').select(); } else post({ cmd: 'searchPanel', open: true });
      return;
    }
    if (e.key !== 'Escape' || !S) return;
    if (S.searchOpen) post({ cmd: 'searchPanel', open: false });
    else if (S.settingsOpen) post({ cmd: 'settings', open: false });
  });

  window.dp = Object.freeze({
    update(state) { S = state; render(); },
    search(r) { R = r; renderSearch(); },
  });
  post({ cmd: 'ready' });
})();
