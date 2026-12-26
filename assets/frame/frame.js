// Duetport frame: rail, Home (decks, history, picks, search), settings and the player dock.
// State comes from the host through window.dp.update(state), dp.search(results), dp.lyrics(words)
// dp.home(data) and dp.mixes(data); clicks go back as small JSON commands. Text is set with textContent only.
(function () {
  'use strict';
  const $ = (id) => document.getElementById(id);
  const post = (o) => { try { window.ipc.postMessage(JSON.stringify(o)); } catch (_) { /* not ready */ } };
  const make = (tag, cls, text) => { const e = document.createElement(tag); if (cls) e.className = cls; if (text != null) e.textContent = text; return e; };
  let S = null;
  let posAt = 0;
  let fetching = false;

  const fmt = (s) => {
    if (s == null || !isFinite(s)) return '0:00';
    s = Math.max(0, Math.floor(s));
    const h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), sec = s % 60;
    return (h ? h + ':' + String(m).padStart(2, '0') : m) + ':' + String(sec).padStart(2, '0');
  };
  // Listening time: "40 s", "45 min", "3 h 12 min".
  const span = (secs) => {
    const s = Math.floor(secs || 0);
    if (s > 0 && s < 60) return s + ' s';
    const m = Math.floor(s / 60);
    return m < 60 ? m + ' min' : Math.floor(m / 60) + ' h ' + (m % 60) + ' min';
  };
  const plural = (n, one, many) => n + ' ' + (n === 1 ? one : many);
  const { label, keys: SVCS } = Services;
  Services.stamp();
  // Everything that exists once per service; gone while that service is off. (Home's picks, the
  // shares of listening time and the hearts depend on more and see to it themselves.)
  const PIECES = '.svc, .deck, .col, [data-home], .vol';
  document.querySelectorAll(PIECES + ', .duet i, .split span').forEach((e) => { e.hidden = true; }); // until the state is here
  const isOn = (k) => !!S && S.services.includes(k);
  const names = () => S.services.map((k) => label[k]);
  const sentence = (a) => (a.length < 2 ? a.join('') : a.slice(0, -1).join(', ') + ' and ' + a[a.length - 1]);
  function renderServices() {
    document.querySelectorAll(PIECES).forEach((e) => { e.hidden = !isOn(e.dataset.svc || e.dataset.home); });
    const n = S.services.length;
    if (document.body.dataset.n !== String(n)) { document.body.dataset.n = n; renderHome(); renderMixes(); if (R) renderSearch(); }
    $('q').placeholder = 'Search ' + sentence(names());
    document.querySelectorAll('[data-service]').forEach((i) => {
      i.checked = isOn(i.dataset.service);
      i.disabled = i.checked && n === 1;
      i.title = i.disabled ? 'At least one service stays on' : '';
    });
  }

  // Artwork square with the service's record underneath (shown until the image loads, or if none).
  function pic(svc, art, round) {
    const p = make('span', 'pic' + (round ? ' round' : ''));
    p.dataset.svc = svc;
    p.appendChild(make('span', 'disc'));
    if (art) { const img = make('img'); img.alt = ''; img.loading = 'lazy'; img.src = art; p.appendChild(img); }
    return p;
  }
  function setImg(img, src) {
    if (src) { if (img.getAttribute('src') !== src) img.src = src; img.hidden = false; } else { img.hidden = true; img.removeAttribute('src'); }
  }

  // ---- sound: mute and volume per service --------------------------------------------------
  const volTouched = Object.fromEntries(SVCS.map((k) => [k, 0]));
  // One speaker in the dock, for the service in the dock (else the one on screen); it opens the
  // volume center, a row per service (mute, level), inside the dock where no page covers it.
  const levelOf = (k) => {
    const input = document.querySelector('#vol-center .vol[data-svc="' + k + '"] input');
    return Date.now() - volTouched[k] < 900 ? input.value / 100 : (S[k].volume == null ? 1 : S[k].volume);
  };
  const soundClasses = (el, st, v) => {
    el.classList.toggle('muted', !!st.userMuted);
    el.classList.toggle('admuted', !st.userMuted && st.muted);
    el.classList.toggle('silent', !!st.userMuted || !!st.muted || v === 0);
    el.classList.toggle('low', v > 0 && v < 0.5);
  };
  const dockSvc = () => {
    const np = S.nowPlaying;
    if (np && isOn(np.svc)) return np.svc;
    return isOn(S.shown) ? S.shown : S.services[0];
  };
  function renderVolume(box) {
    const k = box.dataset.svc;
    const st = S[k];
    const b = box.querySelector('.mute');
    const input = box.querySelector('input');
    // While the user drags, their slider is the truth; the state catches up a moment later.
    const v = levelOf(k);
    if (Date.now() - volTouched[k] >= 900) input.value = Math.round(v * 100);
    input.style.setProperty('--v', Math.round(v * 50) + '%');
    box.classList.toggle('boosted', v > 1);
    const pct = Math.round(v * 100) + '%';
    soundClasses(box, st, v);
    box.querySelector('.pct').textContent = st.userMuted ? 'Muted' : st.muted ? 'Ad' : pct;
    box.querySelector('.pct').title = st.userMuted ? '' : st.muted ? 'Muted during an ad' : '';
    b.title = (st.userMuted ? 'Unmute ' : 'Mute ') + label[k] + (!st.userMuted && st.muted ? ' (muted during an ad)' : '');
    b.setAttribute('aria-label', b.title);
    b.setAttribute('aria-pressed', st.userMuted ? 'true' : 'false');
    input.title = label[k] + ' volume ' + pct;
    input.setAttribute('aria-valuetext', pct);
  }
  function renderVolumeButton() {
    const b = $('vol-btn');
    const k = dockSvc();
    if (!k) return;
    const st = S[k];
    const v = levelOf(k);
    b.dataset.svc = k;
    soundClasses(b, st, v);
    const one = S.services.length < 2;
    b.title = 'Volume: ' + label[k] + ' ' + (st.userMuted ? 'muted' : st.muted ? 'muted during an ad' : Math.round(v * 100) + '%')
      + (one ? '' : '. Click for each service, scroll to change this one');
    b.setAttribute('aria-label', b.title);
  }
  const volCenter = $('vol-center');
  function openVolume(open) {
    if (open === !volCenter.hidden) return;
    if (open) closeSleepMenu(false);
    volCenter.hidden = !open;
    $('vol-btn').setAttribute('aria-expanded', open ? 'true' : 'false');
    $('vol-btn').classList.toggle('on', open);
    if (open) { const i = volCenter.querySelector('.vol:not([hidden]) input'); if (i) i.focus(); }
  }
  function wireVolume(box) {
    const k = box.dataset.svc;
    const input = box.querySelector('input');
    let sentAt = 0;
    let timer = 0;
    const send = () => { clearTimeout(timer); timer = 0; sentAt = Date.now(); post({ cmd: 'volume', svc: k, v: input.value / 100 }); };
    const changed = (final) => {
      volTouched[k] = Date.now();
      input.style.setProperty('--v', input.value / 2 + '%');
      if (S) { renderVolume(box); renderVolumeButton(); }
      // At most every 60 ms while dragging, and always the final value.
      if (final || Date.now() - sentAt >= 60) send(); else if (!timer) timer = setTimeout(send, 60);
    };
    input.addEventListener('input', () => changed(false));
    input.addEventListener('change', () => changed(true));
    box.nudge = (up) => {
      input.value = Math.max(0, Math.min(200, Number(input.value) + (up ? 5 : -5)));
      changed(true);
    };
    box.addEventListener('wheel', (e) => { e.preventDefault(); box.nudge(e.deltaY < 0); }, { passive: false });
  }

  // ---- state -------------------------------------------------------------------------------
  function render() {
    if (!S) return;
    renderServices();
    const panel = S.settingsOpen || S.homeOpen;
    document.querySelectorAll('.svc').forEach((b) => {
      const k = b.dataset.svc;
      b.classList.toggle('active', S.shown === k && !panel);
      b.classList.toggle('playing', !!(S[k] && S[k].playing));
    });
    document.querySelectorAll('.vol').forEach(renderVolume);
    renderVolumeButton();

    const np = S.nowPlaying;
    const bar = $('bar');
    if (np) bar.dataset.svc = np.svc; else delete bar.dataset.svc;
    if (np) {
      $('title').textContent = np.title || (np.inAd ? 'Advertisement' : label[np.svc]);
      // "on Spotify" opens the list to play this song on another service.
      const can = !np.inAd && !!np.title && S.elsewhere.on.some((k) => k !== np.svc);
      $('sub-t').textContent = [np.artist, can ? '' : 'on ' + np.label].filter(Boolean).join(' · ') + (can && np.artist ? ' · ' : '');
      $('play-on').hidden = !can;
      if ($('play-on').dataset.on !== np.svc) {
        $('play-on').dataset.on = np.svc;
        $('play-on').replaceChildren(make('span', '', 'on ' + np.label), icon(SWAP, 14));
      }
      $('play-on').title = 'Play this song on another service';
      $('play-on').setAttribute('aria-label', 'Playing on ' + np.label + '. Play this song on another service');
      setImg($('art'), np.artwork);
      setImg($('dock-bg'), np.artwork);
      $('ad-badge').hidden = !np.inAd;
      $('skip-ad').hidden = !np.canSkipAd;
      Services.skipRoom($('skip-ad'), np, 'dock', post);
      // SVG elements ignore the .hidden property; only the attribute works on them.
      $('ico-play').toggleAttribute('hidden', !!np.playing);
      $('ico-pause').toggleAttribute('hidden', !np.playing);
      $('play').title = np.playing ? 'Pause' : 'Play';
      $('play').disabled = false;
      $('next').disabled = !np.canNext;
      $('prev').disabled = !np.canPrevious;
    } else {
      $('title').textContent = 'Nothing playing';
      const sh = S[S.shown];
      $('play-on').hidden = true;
      $('sub-t').textContent = sh && sh.failed ? "Couldn't load " + label[S.shown] : sh && sh.loaded ? 'Play something in ' + (S.services.length > 1 ? 'any service' : label[S.shown]) : 'Loading ' + label[S.shown];
      setImg($('art'), null);
      setImg($('dock-bg'), null);
      $('ad-badge').hidden = true;
      $('skip-ad').hidden = true;
      Services.skipRoom($('skip-ad'), null, 'dock', post);
      $('ico-play').toggleAttribute('hidden', false); $('ico-pause').toggleAttribute('hidden', true);
      $('play').disabled = false; $('next').disabled = true; $('prev').disabled = true;
    }
    Services.renderHearts($('hearts'), S);
    renderLikePick();
    renderQueue();
    renderLyrics();
    renderSleep();
    const qa = $('q-add');
    qa.disabled = !(np && np.canQueue);
    qa.title = qa.disabled ? 'Add the song playing to ' + target() + ' (needs a song with its own link)' : 'Add "' + (np.title || '') + '" to ' + target();
    qa.setAttribute('aria-label', qa.disabled ? 'Add the song playing to ' + target() : qa.title);
    renderAdding();
    renderMixPick();
    renderElsePick();
    posAt = performance.now();
    tick();
    lyFollow();

    renderDecks();
    $('settings').hidden = !S.settingsOpen;
    $('settings-btn').classList.toggle('active', !!S.settingsOpen);
    setHomeOpen(!!S.homeOpen && !S.settingsOpen);
    // Behind the like list there is nothing to load: the page only stepped aside.
    $('placeholder').hidden = !!panel || !!(S.likes && S.likes.finder) || !!(S.mixes && S.mixes.pick) || !!(S.elsewhere && S.elsewhere.list) || !!(S.queue && !S.queue.beside && (S.queue.open || (S.lyrics && S.lyrics.open)));
    // The shown service's page could not load: the app hides it and this says so.
    const failed = !!(S[S.shown] && S[S.shown].failed);
    $('placeholder').classList.toggle('failed', failed);
    $('placeholder-text').textContent = failed ? "Couldn't load " + label[S.shown] + '. Check your connection.' : 'Loading ' + label[S.shown];
    $('retry').hidden = !failed;
    document.querySelectorAll('[data-setting]').forEach((i) => { i.checked = !!S.settings[i.dataset.setting]; });
    const link = S.discordLink;
    $('discord-link').hidden = !link;
    $('discord-link').textContent = !link ? '' : link === 'connected' ? 'Connected to Discord.' : link === 'waiting' ? 'Discord is not running on this PC. Duetport keeps looking for it.'
      : 'Discord turned the status down (' + link + ').';
    $('version').textContent = S.version;
    const up = $('update-btn');
    up.hidden = !S.update;
    if (S.update) up.title = 'Duetport ' + S.update.version + ' is out. Opens the release page.';

    if (S.updateDue && !fetching) checkUpdate();
  }

  // ---- likes -------------------------------------------------------------------------------
  // The hearts themselves are in services.js; this is the list of matches another service's heart opens.
  const HEART = 'M12 20.2l-1.1-1C6.3 15 3.3 12.3 3.3 8.9A4.5 4.5 0 0 1 7.8 4.4c1.6 0 3.1.7 4.2 2 1.1-1.3 2.6-2 4.2-2a4.5 4.5 0 0 1 4.5 4.5c0 3.4-3 6.1-7.6 10.3z';
  const heartIcon = (size) => {
    const ns = 'http://www.w3.org/2000/svg';
    const svg = document.createElementNS(ns, 'svg');
    svg.setAttribute('viewBox', '0 0 24 24'); svg.setAttribute('width', size); svg.setAttribute('height', size); svg.setAttribute('aria-hidden', 'true');
    const path = document.createElementNS(ns, 'path'); path.setAttribute('d', HEART); svg.appendChild(path);
    return svg;
  };
  let lpId = 0;
  let lpRows = '';
  const closeLikePick = () => post({ cmd: 'likeClose' });
  function placeLikePick(el, by) {
    const box = el || $('like-pick');
    const f = S && S.likes && S.likes.finder;
    const own = likeOpener && likeOpener.isConnected && likeOpener;
    const h = by || own || (f && document.querySelector('.heart[data-svc="' + f.svc + '"]'));
    const w = Math.min(440, innerWidth - 24);
    const left = h ? h.getBoundingClientRect().left + 16 - w / 2 : 12;
    box.style.width = w + 'px';
    box.style.left = Math.max(12, Math.min(innerWidth - w - 12, left)) + 'px';
  }
  function renderLikePick() {
    const box = $('like-pick');
    const f = S.likes && S.likes.finder;
    if (!f) {
      if (!box.hidden) {
        const had = box.contains(document.activeElement);
        box.hidden = true; $('scrim').hidden = true;
        if (had && likeOpener) { const again = likeOpener.isConnected ? likeOpener : document.querySelector('.rowheart[data-key="' + CSS.escape(likeOpener.dataset.key) + '"]'); if (again) again.focus(); }
        else if (had) { const h = document.querySelector('.heart[data-svc="' + box.dataset.svc + '"]'); if (h && !$('hearts').hidden) h.focus(); }
      }
      lpId = 0; lpRows = ''; likeOpener = null;
      return;
    }
    const name = label[f.svc];
    box.dataset.svc = f.svc;
    $('lp-title').textContent = 'Like on ' + name;
    $('lp-tabs').hidden = S.services.length < 2;
    $('lp-tabs').querySelectorAll('button').forEach((b) => { b.hidden = !isOn(b.dataset.svc); b.setAttribute('aria-pressed', b.dataset.svc === f.svc ? 'true' : 'false'); });
    if (f.matches.some((m) => m.liked && m.idx === f.idx) && f.status === 'saved') {
      const k = songKey(f.title, f.artist);
      likedHere.add(k);
      document.querySelectorAll('.rowheart').forEach((b) => { if (b.dataset.key === k) b.classList.add('liked'); });
    }
    $('lp-for').textContent = 'Matches for ' + [f.title, f.artist].filter(Boolean).join(' · ');
    $('lp-q').setAttribute('aria-label', 'Search ' + name + ' for');
    const fresh = box.hidden || lpId !== f.id;
    box.hidden = false; $('scrim').hidden = false;
    if (fresh) { lpId = f.id; $('lp-q').value = f.query; lpRows = ''; placeLikePick(); }
    if (fresh && !box.contains(document.activeElement)) $('lp-q').focus();

    const st = $('lp-status');
    const n = f.matches.length;
    const msg = {
      searching: 'Searching ' + name,
      failed: "Couldn't search " + name + (f.error ? ': ' + f.error : ''),
      saved: 'Added to your liked songs on ' + name + '. Like more, or click outside this list to close it.',
      saveFailed: name + " didn't take the like. Try again, or like it in " + name + '.',
    }[f.failed.length && f.status === 'saved' ? 'saveFailed' : f.status] || (n ? '' : 'No songs found on ' + name + '. Try other words above.');
    // A service nobody is signed in to has nothing to like with: say that instead.
    const out = S[f.svc].signedIn === false && f.status !== 'searching';
    st.textContent = out ? "You're not signed in to " + name + '. Open it and sign in to like songs there.' : msg;
    st.classList.toggle('good', !out && f.status === 'saved' && !f.failed.length);
    st.classList.toggle('bad', f.status === 'failed' || f.failed.length > 0);

    // The list stays open for more likes, until the user closes it. Its rows are built once: a row
    // replaced between the press and the release of the mouse would lose the click.
    const list = $('lp-list');
    const rows = JSON.stringify([f.id, f.matches.map((m) => [m.idx, m.title, m.subtitle, m.art])]);
    if (rows !== lpRows) {
      const focusIdx = list.contains(document.activeElement) ? document.activeElement.dataset.idx : null;
      lpRows = rows;
      list.replaceChildren(...f.matches.map((m) => {
        const r = make('button', 'lp-row');
        r.type = 'button';
        r.dataset.idx = m.idx;
        r.setAttribute('role', 'listitem');
        const t = make('span', 't');
        t.appendChild(make('b', null, m.title));
        const sub = make('span');
        if (m.explicit) { const e = make('span', 'e', 'E'); e.title = 'Explicit'; sub.appendChild(e); }
        sub.appendChild(document.createTextNode(m.subtitle || ''));
        t.appendChild(sub);
        const state = make('span', 'lp-state');
        state.append(heartIcon(16), make('span'));
        r.append(pic(f.svc, m.art), t, state);
        r.addEventListener('click', () => post({ cmd: 'likePick', id: f.id, idx: m.idx }));
        return r;
      }));
      if (focusIdx != null) (list.querySelector('[data-idx="' + focusIdx + '"]') || $('lp-close')).focus();
    }
    f.matches.forEach((m, i) => {
      const r = list.children[i];
      const saving = (f.status === 'saving' && f.idx === m.idx) || f.waiting.includes(m.idx);
      const word = m.liked ? 'Liked' : saving ? 'Liking' : f.failed.includes(m.idx) ? 'Try again' : 'Like';
      r.classList.toggle('liked', !!m.liked);
      r.classList.toggle('saving', saving && !m.liked);
      r.querySelector('.lp-state').lastElementChild.textContent = word;
      r.title = m.liked ? 'Already in your liked songs on ' + name : 'Like this one on ' + name;
      r.setAttribute('aria-label', m.title + (m.subtitle ? ', ' + m.subtitle : '') + '. ' + word);
    });
  }
  function likePickKeys(e) {
    if (e.key === 'Escape') { e.preventDefault(); closeLikePick(); return true; }
    if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return false;
    const rows = Array.from($('lp-list').querySelectorAll('.lp-row:not(:disabled)'));
    if (!rows.length) return true;
    e.preventDefault();
    const i = rows.indexOf(document.activeElement);
    const next = e.key === 'ArrowDown' ? (i < 0 ? 0 : Math.min(rows.length - 1, i + 1)) : (i <= 0 ? -1 : i - 1);
    if (next < 0) $('lp-q').focus(); else rows[next].focus();
    return true;
  }

  // The decks: each service's current (or last) track and its own play button.
  function renderDecks() {
    document.querySelectorAll('.deck').forEach((d) => {
      const k = d.dataset.svc;
      const st = S[k];
      const heard = !!(st.heard && st.title);
      d.classList.toggle('playing', !!st.playing);
      d.classList.toggle('idle', !heard);
      d.querySelector('.deck-title').textContent = heard ? st.title : 'Nothing playing yet';
      let sub;
      d.querySelector('.deck-retry').hidden = !st.failed;
      d.querySelector('.deck-play').hidden = !!st.failed;
      if (st.failed) sub = "Couldn't load. Check your connection.";
      else if (!st.loaded) sub = 'Loading';
      else if (st.playing && st.inAd) sub = 'Ad playing';
      else if (st.playing) sub = st.artist || 'Playing';
      else if (heard) sub = [st.artist, 'Paused'].filter(Boolean).join(' · ');
      else if (st.signedIn === false) sub = 'Not signed in. Open it to sign in.';
      else sub = 'Press play, or search above';
      d.querySelector('.deck-sub').textContent = sub;
      setImg(d.querySelector('.deck-art img'), heard ? st.artwork : null);
      const b = d.querySelector('.deck-play');
      b.setAttribute('aria-label', (st.playing ? 'Pause ' : 'Play ') + label[k]);
      b.title = b.getAttribute('aria-label');
    });
  }

  // ---- home panel --------------------------------------------------------------------------
  let homeShown = false;
  function setHomeOpen(open) {
    $('home').hidden = !open;
    $('home-btn').classList.toggle('active', open);
    if (open && !homeShown) { const q = $('q'); if (!mixNamed()) { q.focus(); q.select(); } }
    homeShown = open;
  }
  // The body under the box: Home (or the open mix) while nothing is typed, results once something is.
  function showResults() {
    const typed = $('q').value.trim() !== '';
    const mix = !!(M && M.open);
    $('home-body').hidden = typed || mix;
    $('mix-view').hidden = typed || !mix;
    $('results').hidden = !typed;
  }

  // A song's heart, on Home and in the search results: opens the like list for it, first in the
  // song's own service; the list's buttons switch to any other service that is on.
  const likedHere = new Set();
  const songKey = (title, artist) => (title + '\n' + (artist || '')).toLowerCase();
  let likeOpener = null;
  function rowHeart(svc, title, artist) {
    const b = make('button', 'rowheart');
    b.type = 'button';
    b.dataset.key = songKey(title, artist);
    b.appendChild(heartIcon(17));
    const on = S.services.map((k) => label[k]);
    b.title = 'Like "' + title + '" on ' + (on.length > 1 ? on.slice(0, -1).join(', ') + ' or ' + on[on.length - 1] : on[0]);
    b.setAttribute('aria-label', b.title);
    b.classList.toggle('liked', likedHere.has(b.dataset.key));
    b.addEventListener('click', (e) => {
      e.stopPropagation();
      likeOpener = b;
      post({ cmd: 'likeSong', svc: isOn(svc) ? svc : S.services[0], from: svc, title, artist: artist || '' });
    });
    return b;
  }
  const withHeart = (el, svc, title, artist) => { const c = make('div', 'cell'); c.append(el, rowHeart(svc, title, artist)); return c; };
  // A pick or a result names its artist in the line below the title: "Song · Band · Album".
  const KIND_WORD = /^(song|video|single|music video|track|explicit)$/i;
  const artistIn = (sub) => (sub || '').split(/\s*[·•]\s*/).find((x) => x && !KIND_WORD.test(x)) || '';

  // ---- home data: history, stats, picks ----------------------------------------------------
  let H = null;
  let range = 'week';
  // How many columns of at least `min` px fit in `el`.
  const fit = (el, min, gap) => Math.max(1, Math.floor((el.clientWidth + gap) / (min + gap)));

  function chip(r) {
    const b = make('button', 'chip');
    b.type = 'button';
    b.dataset.svc = r.svc;
    const txt = make('span', 'txt');
    const s = make('span', 's');
    if (r.explicit) { const e = make('span', 'e', 'E'); e.title = 'Explicit'; s.appendChild(e); }
    s.appendChild(document.createTextNode(r.artist || label[r.svc]));
    txt.append(make('span', 't', r.title), s);
    b.append(pic(r.svc, r.art), txt, make('span', 'disc'));
    b.title = 'Play "' + r.title + '" in ' + label[r.svc];
    b.setAttribute('aria-label', b.title);
    b.addEventListener('click', () => post({ cmd: 'replay', svc: r.svc, link: r.link }));
    const sw = swap('round sm swap', r.title, r.svc, { from: 'recent', svc: r.svc, link: r.link });
    if (!sw) return b;
    const box = make('div', 'chipbox');
    box.append(b, sw);
    return box;
  }

  function tile(svc, p) {
    const b = make('button', 'tile');
    b.type = 'button';
    b.dataset.svc = svc;
    b.append(pic(svc, p.art, p.kind === 'artist'), make('span', 't', p.title), make('span', 's', p.subtitle || ''));
    const verb = p.kind === 'song' || p.kind === 'video' ? 'Play ' : 'Open ';
    b.title = verb + '"' + p.title + '" in ' + label[svc];
    b.setAttribute('aria-label', b.title);
    b.addEventListener('click', () => post({ cmd: 'openPick', svc, id: H.picks[svc].id, idx: p.idx }));
    return b;
  }

  function renderHome() {
    if (!H || !S) return;
    const on = !!H.history;
    // Jump back in: two lines of rows.
    const rec = $('recent');
    const cols = fit(rec, 240, 10);
    rec.style.gridTemplateColumns = 'repeat(' + cols + ', minmax(0, 1fr))';
    const recent = (H.recent || []).filter((r) => isOn(r.svc));
    rec.replaceChildren(...recent.slice(0, cols * 2).map((r) => withHeart(chip(r), r.svc, r.title, r.artist)));
    $('recent-empty').hidden = !on || recent.length > 0;
    $('recent-shelf').hidden = !on;
    $('week-shelf').hidden = !on;
    $('history-off').hidden = on;
    renderStats();
    // Picks from each service's own home page: one row each.
    for (const svc of SVCS) {
      const shelf = document.querySelector('.picks[data-picks="' + svc + '"]');
      const list = (H.picks && H.picks[svc] && H.picks[svc].items) || [];
      shelf.hidden = !list.length || !isOn(svc);
      if (shelf.hidden) continue;
      const t = shelf.querySelector('.tiles');
      const n = fit(t, 150, 16);
      t.style.gridTemplateColumns = 'repeat(' + n + ', minmax(0, 1fr))';
      t.replaceChildren(...list.slice(0, n).map((p) => (p.kind === 'song' || p.kind === 'video' ? withHeart(tile(svc, p), svc, p.title, artistIn(p.subtitle)) : tile(svc, p))));
    }
    $('history-count').textContent = on || H.plays ? plural(H.plays || 0, 'play', 'plays') + ' recorded, kept only on this PC.' : 'Nothing recorded.';
  }

  function renderStats() {
    const st = H && H.stats && H.stats[range];
    if (!st) return;
    $('st-total').textContent = span(st.secs);
    // Time counts from 5 s of a song, a play from 30 s (or half the song), so the first
    // seconds of listening have time but no plays yet: say that, not "nothing played".
    const when = range === 'week' ? ' in the last 7 days' : ' in all';
    $('st-plays').textContent = st.plays ? plural(st.plays, 'play', 'plays') + when
      : st.secs ? 'A song counts as a play after 30 s'
      : range === 'week' ? 'Nothing played in the last 7 days' : 'No plays yet';
    const total = SVCS.reduce((n, k) => n + (st[k] || 0), 0);
    // Whole percents that add up to 100: the largest remainders are rounded up.
    const exact = SVCS.map((k) => (total ? ((st[k] || 0) / total) * 100 : 0));
    const pct = exact.map(Math.floor);
    const up = SVCS.map((_, i) => i).sort((a, b) => (exact[b] - pct[b]) - (exact[a] - pct[a]));
    if (total) for (let left = Math.round(100 - pct.reduce((a, b) => a + b, 0)), i = 0; i < left; i++) pct[up[i]]++;
    for (const [i, svc] of SVCS.entries()) {
      $('st-' + svc).textContent = pct[i] + '%';
      // A service that is off keeps its share of what was played.
      document.querySelector('.split span[data-svc="' + svc + '"]').hidden = !isOn(svc) && !st[svc];
      const part = document.querySelector('.duet i[data-svc="' + svc + '"]');
      part.hidden = !st[svc]; // no gap for nothing
      part.style.width = (total ? ((st[svc] || 0) / total) * 100 : 0) + '%';
    }
    const list = (el, items, row) => {
      el.replaceChildren(...(items.length ? items.map(row) : [make('li', 'none', 'Nothing yet')]));
    };
    // A name is a button: an artist or album is looked up in every service, a song plays again.
    const go = (text, tip, act, cls) => {
      const b = make('button', 'go' + (cls ? ' ' + cls : ''), text);
      b.type = 'button';
      b.title = tip;
      b.addEventListener('click', act);
      return b;
    };
    const artistGo = (name, cls) => go(name, 'Look up ' + name + ' in ' + sentence(names()), () => lookUp(name, 'artists'), cls);
    list($('st-artists'), st.artists || [], (a) => {
      const li = make('li');
      const t = make('span', 't');
      t.appendChild(artistGo(a.name));
      li.append(t, make('span', 'n', span(a.secs)));
      return li;
    });
    list($('st-albums'), st.albums || [], (a) => {
      const li = make('li');
      const t = make('span', 't');
      t.appendChild(go(a.title, 'Look up the album ' + a.title + ' in ' + sentence(names()), () => lookUp([a.title, a.artist].filter(Boolean).join(' '), 'albums')));
      if (a.artist) t.appendChild(artistGo(a.artist, 'by'));
      li.append(pic('', a.art), t, make('span', 'n', span(a.secs)));
      return li;
    });
    list($('st-songs'), st.songs || [], (s) => {
      const li = make('li');
      const t = make('span', 't');
      // A song whose service is off, or with no address, is looked up instead of played.
      const playable = s.link && isOn(s.svc);
      t.appendChild(go(s.title, playable ? 'Play "' + s.title + '" in ' + label[s.svc] : 'Look up ' + s.title,
        () => (playable ? post({ cmd: 'replay', svc: s.svc, link: s.link }) : lookUp([s.title, s.artist].filter(Boolean).join(' '), 'songs'))));
      if (s.artist) t.appendChild(artistGo(s.artist, 'by'));
      const d = make('i', 'dot'); d.dataset.svc = s.svc; d.title = label[s.svc];
      li.append(t, rowHeart(s.svc, s.title, s.artist), make('span', 'n', plural(s.plays, 'play', 'plays')), d);
      return li;
    });
    document.querySelectorAll('.seg button').forEach((b) => b.setAttribute('aria-checked', b.dataset.range === range ? 'true' : 'false'));
    roving(document.querySelector('.seg'));
  }

  // ---- search ----------------------------------------------------------------------------------
  let R = null;
  let lastQuery = '';
  let filter = 'all';
  const FILTERS = {
    songs: ['song', 'video'], albums: ['album'], artists: ['artist', 'profile'],
    playlists: ['playlist'], podcasts: ['podcast', 'episode', 'audiobook'],
  };
  const keep = (h) => filter === 'all' || FILTERS[filter].includes(h.kind);

  const count = (n) => n + (n === 1 ? ' result' : ' results');
  const status = (side) => {
    // What the filter shows, not everything that came back.
    const n = side.items.filter(keep).length;
    // Searching again for newer text: the count of what is still shown, with the spinner.
    if (side.busy && side.items.length) return count(n);
    switch (side.status) {
      case 'searching': return 'Searching';
      case 'partial': return count(n) + ' so far';
      case 'done': return count(n) + (side.ms != null ? ' in ' + (side.ms / 1000).toFixed(1) + ' s' : '');
      case 'empty': return 'Nothing found';
      case 'failed': return side.error || 'Search failed';
      default: return '';
    }
  };

  const ICON_PLAY = 'M8 5v14l11-7z';
  const ICON_OPEN = 'M9 6l6 6l-6 6';
  function goIcon(play) {
    const ns = 'http://www.w3.org/2000/svg';
    const svg = document.createElementNS(ns, 'svg');
    svg.setAttribute('viewBox', '0 0 24 24'); svg.setAttribute('width', '18'); svg.setAttribute('height', '18'); svg.setAttribute('aria-hidden', 'true');
    const p = document.createElementNS(ns, 'path');
    p.setAttribute('d', play ? ICON_PLAY : ICON_OPEN);
    if (play) p.setAttribute('fill', 'currentColor');
    else { p.setAttribute('fill', 'none'); p.setAttribute('stroke', 'currentColor'); p.setAttribute('stroke-width', '2.2'); p.setAttribute('stroke-linecap', 'round'); p.setAttribute('stroke-linejoin', 'round'); }
    svg.appendChild(p);
    const g = make('span', 'go');
    g.appendChild(svg);
    return g;
  }

  function hitButton(svc, id, h, top) {
    const b = make('button', 'hit' + (top ? ' top' : ''));
    b.type = 'button';
    b.dataset.svc = svc;
    const round = h.kind === 'artist' || h.kind === 'profile';
    const txt = make('span', 'txt');
    // Some services repeat the kind as the subtitle ("Artist"); say it once.
    const sub = (h.subtitle || '').split(' · ').filter((p) => p && p.toLowerCase() !== (h.label || '').toLowerCase());
    const s = make('span', 's');
    if (h.paid) sub.unshift('SoundCloud Go+ only');
    if (h.explicit) { const e = make('span', 'e', 'E'); e.title = 'Explicit'; s.appendChild(e); }
    s.appendChild(document.createTextNode([h.label].concat(sub).filter(Boolean).join(' · ')));
    txt.append(make('span', 't', h.title), s);
    const play = h.kind === 'song' || h.kind === 'video' || h.kind === 'episode';
    b.append(pic(svc, h.art, round), txt, goIcon(play));
    b.title = (play ? 'Play ' : 'Open ') + (h.explicit ? 'explicit ' : '') + (h.label ? h.label.toLowerCase() + ' ' : '') + '"' + h.title + '" in ' + label[svc];
    b.setAttribute('aria-label', b.title);
    b.addEventListener('click', () => post({ cmd: 'pick', svc, id, idx: h.idx }));
    const li = make('li');
    li.appendChild(b);
    // Another service may have it, above all when this one wants a paid account for it.
    const sw = (h.kind === 'song' || h.kind === 'video') && swap('add swap' + (h.paid ? ' paid' : ''), h.title, svc, { from: 'search', svc, id, idx: h.idx });
    if (sw) { li.classList.add('can-add'); li.appendChild(sw); }
    if (h.kind === 'song' || h.kind === 'video') { li.classList.add('can-add'); li.appendChild(rowHeart(svc, h.title, artistIn(h.subtitle))); }
    if (h.canQueue) {
      // Add to the queue: the + beside it, or Shift+Enter on the result.
      const a = make('button', 'add');
      a.type = 'button';
      a.title = 'Add "' + h.title + '" to ' + target();
      a.setAttribute('aria-label', a.title);
      a.appendChild(plusIcon());
      const add = () => { post({ cmd: 'queueAdd', svc, id, idx: h.idx }); a.classList.add('done'); setTimeout(() => a.classList.remove('done'), 1200); };
      a.addEventListener('click', add);
      b.addEventListener('keydown', (e) => { if (e.key === 'Enter' && e.shiftKey) { e.preventDefault(); add(); } });
      li.classList.add('can-add');
      li.appendChild(a);
    }
    return li;
  }
  function plusIcon() {
    const ns = 'http://www.w3.org/2000/svg';
    const svg = document.createElementNS(ns, 'svg');
    svg.setAttribute('viewBox', '0 0 24 24'); svg.setAttribute('width', '18'); svg.setAttribute('height', '18'); svg.setAttribute('aria-hidden', 'true');
    const p = document.createElementNS(ns, 'path');
    p.setAttribute('d', 'M12 5v14M5 12h14'); p.setAttribute('fill', 'none'); p.setAttribute('stroke', 'currentColor'); p.setAttribute('stroke-width', '2'); p.setAttribute('stroke-linecap', 'round');
    svg.appendChild(p);
    return svg;
  }

  // ---- mixes -------------------------------------------------------------------------------
  // The user's own playlists. The host owns them; the window gets names, songs and artwork.
  let M = null;
  let mixKey = '';
  let mixFocus = null; // the song to focus again after a keyboard move
  let mixNew = false; // a mix was just made: its name is ready to be typed over
  let mixSeen = null;
  let mixTarget = '';
  const adding = () => (S && S.mixes && S.mixes.adding) || null;
  // Where every + adds to now.
  const target = () => (adding() ? '"' + adding().name + '"' : 'the queue');
  const mixNamed = () => document.activeElement === $('mix-name');
  function cover(el, m) {
    const art = m.art.length >= 4 ? m.art : m.art.slice(0, 1);
    el.classList.toggle('four', art.length === 4);
    el.replaceChildren(...(art.length ? art.map((a) => pic(a.svc, a.art)) : [pic(m.svcs[0] || '', null)]));
  }
  const mixLine = (m) => [plural(m.count, 'song', 'songs')].concat(m.svcs.map((k) => label[k])).join(' \u00b7 ');
  function icon(d, size, fill) {
    const ns = 'http://www.w3.org/2000/svg';
    const svg = document.createElementNS(ns, 'svg');
    for (const [k, v] of [['viewBox', '0 0 24 24'], ['width', size], ['height', size], ['aria-hidden', 'true']]) svg.setAttribute(k, v);
    const p = document.createElementNS(ns, 'path');
    p.setAttribute('d', d);
    if (fill) p.setAttribute('fill', 'currentColor');
    else for (const [k, v] of [['fill', 'none'], ['stroke', 'currentColor'], ['stroke-width', '1.8'], ['stroke-linecap', 'round'], ['stroke-linejoin', 'round']]) p.setAttribute(k, v);
    svg.appendChild(p);
    return svg;
  }
  const SHUFFLE = 'M4 7h3.5c2 0 3 1 4.5 3.5S15.5 17 17.5 17H20M4 17h3.5c1 0 1.8-.3 2.5-.9M14.5 7.9c.7-.6 1.5-.9 3-.9H20M17.5 4.5L20 7l-2.5 2.5M17.5 14.5L20 17l-2.5 2.5';
  function act(cls, name, svg, cmd) {
    const b = make('button', cls);
    b.type = 'button';
    b.title = name;
    b.setAttribute('aria-label', name);
    b.appendChild(svg);
    b.addEventListener('click', () => post(cmd));
    return b;
  }
  // ---- play it elsewhere -------------------------------------------------------------------
  const SWAP = 'M4 8.5h14M14.5 5L18 8.5 14.5 12M20 15.5H6M9.5 12L6 15.5 9.5 19';
  // The button on a song's row; none when no other service is on.
  function swap(cls, title, svc, ref) {
    if (!S || !S.elsewhere.on.some((k) => k !== svc)) return null;
    return act(cls, 'Play "' + title + '" on another service', icon(SWAP, 16), Object.assign({ cmd: 'playOn' }, ref));
  }
  let elseFrom = null;
  let elseBy = null; // what had the keyboard when the list opened
  let elseKey = '';
  let onKey = null;
  function renderElsePick() {
    const l = S.elsewhere && S.elsewhere.list;
    const box = $('else-pick');
    if (!l) {
      if (!box.hidden) { box.hidden = true; elseKey = ''; if (elseBy && elseBy.isConnected) elseBy.focus(); elseBy = null; }
      return;
    }
    const fresh = box.hidden;
    if (fresh) { elseBy = elseFrom || document.activeElement; elseFrom = null; }
    box.hidden = false;
    $('ep-title').textContent = l.why ? 'Pick a match' : 'Play on another service';
    $('ep-for').textContent = [l.title, l.artist].filter(Boolean).join(' \u00b7 ');
    $('ep-status').textContent = l.looking ? 'Looking on ' + label[l.looking] : l.none ? 'No song like this found there.' : l.matches.length ? (l.why ? l.why[0].toUpperCase() + l.why.slice(1) + '. ' : '') + 'These look like it. Pick the one to play.' : '';
    const key = JSON.stringify([l.on, l.looking, l.matches, l.title]);
    if (key !== elseKey) {
      elseKey = key;
      $('ep-on').replaceChildren(...l.on.map((k) => {
        const b = make('button', 'pill');
        b.type = 'button';
        b.dataset.svc = k;
        b.append(make('span', 'disc'), document.createTextNode(label[k]));
        b.disabled = l.looking === k;
        b.title = 'Look for this song on ' + label[k];
        b.addEventListener('click', () => post({ cmd: 'playOnIn', svc: k }));
        return b;
      }));
      $('ep-list').replaceChildren(...l.matches.map((m, n) => {
        const r = make('button', 'lp-row');
        r.type = 'button';
        r.dataset.svc = m.svc;
        const t = make('span', 't');
        t.append(make('b', '', m.title), make('span', '', [m.artist, label[m.svc]].filter(Boolean).join(' \u00b7 ')));
        r.append(pic(m.svc, m.art), t, make('span', 'lp-state', 'Play'));
        r.title = 'Play "' + m.title + '" on ' + label[m.svc];
        r.addEventListener('click', () => post({ cmd: 'playOnPick', n }));
        return r;
      }));
      if (fresh || !box.contains(document.activeElement)) (box.querySelector('.ep-on button:not(:disabled), .lp-row') || $('ep-close')).focus();
      if (!fresh && l.matches.length) $('ep-list').firstElementChild.focus();
    }
    // Over what opened it; asked for from a row, over the dock's tools.
    placeLikePick(box, elseBy && elseBy.closest('#bar') ? elseBy : $('vol-btn'));
  }
  function elseKeys(e) {
    if (e.key === 'Escape') { e.preventDefault(); post({ cmd: 'playOnClose' }); return true; }
    const all = Array.from($('else-pick').querySelectorAll('button')).filter((x) => !x.disabled && x.offsetParent);
    const i = all.indexOf(document.activeElement);
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      const rows = all.filter((x) => x.id !== 'ep-close');
      const at = rows.indexOf(document.activeElement) + (e.key === 'ArrowDown' ? 1 : -1);
      if (rows.length) rows[Math.max(0, Math.min(rows.length - 1, at))].focus();
      return true;
    }
    if (e.key === 'Tab' && all.length && (i < 0 || i === (e.shiftKey ? 0 : all.length - 1))) { e.preventDefault(); all[e.shiftKey ? all.length - 1 : 0].focus(); return true; }
    return false;
  }

  function mixCard(m) {
    const box = make('div', 'mixcard');
    box.dataset.mix = m.id;
    const open = make('button', 'mix-open');
    open.type = 'button';
    open.title = 'Open "' + m.name + '"';
    const c = make('span', 'cover');
    cover(c, m);
    const txt = make('span', 'txt');
    txt.append(make('span', 't', m.name), make('span', 's', plural(m.count, 'song', 'songs')));
    open.append(c, txt);
    open.addEventListener('click', () => post({ cmd: 'mixOpen', id: m.id }));
    box.appendChild(open);
    if (m.count > m.off) {
      box.append(act('round sm', 'Shuffle "' + m.name + '"', icon(SHUFFLE, 18), { cmd: 'mixPlay', id: m.id, shuffle: true }),
        act('round sm mix-go', 'Play "' + m.name + '"', icon(ICON_PLAY, 20, true), { cmd: 'mixPlay', id: m.id }));
    }
    return box;
  }
  function mixRow(it, i, n) {
    const id = M.open.id;
    const li = make('li', 'q-row' + (it.off ? ' off' : ''));
    li.dataset.svc = it.svc;
    li.dataset.id = it.id;
    const main = make('button', 'q-main');
    main.type = 'button';
    const txt = make('span', 'txt');
    txt.append(make('span', 't', it.title), make('span', 's', [it.artist, label[it.svc] + (it.off ? ' is off' : '')].filter(Boolean).join(' \u00b7 ')));
    main.append(make('span', 'num', String(i + 1)), pic(it.svc, it.art), txt);
    main.disabled = it.off;
    main.title = it.off ? label[it.svc] + ' is switched off in Settings' : 'Play the mix from "' + it.title + '"';
    main.setAttribute('aria-label', (i + 1) + '. ' + it.title + (it.artist ? ', ' + it.artist : '') + ', ' + label[it.svc] + '. Enter plays the mix from here; Alt and arrow keys move it.');
    main.addEventListener('click', () => post({ cmd: 'mixPlay', id, song: it.id }));
    li.addEventListener('keydown', (e) => {
      if (!e.altKey || (e.key !== 'ArrowUp' && e.key !== 'ArrowDown')) return;
      e.preventDefault();
      e.stopPropagation();
      const to = i + (e.key === 'ArrowUp' ? -1 : 1);
      if (to < 0 || to >= n) return;
      mixFocus = it.id;
      post({ cmd: 'mixMove', id, song: it.id, to });
    });
    const sw = swap('round sm q-x', it.title, it.svc, { from: 'mix', id, song: it.id });
    li.append(main, rowHeart(it.svc, it.title, it.artist));
    if (sw) li.append(sw);
    li.append(act('round sm q-x', 'Remove "' + it.title + '" from this mix', xIcon(), { cmd: 'mixRemove', id, song: it.id }));
    wireDrag(li, it.id, (from) => post({ cmd: 'mixMove', id, song: from, to: i }));
    return li;
  }
  function renderMixes() {
    if (!M || !S) return;
    const grid = $('mixes');
    grid.style.gridTemplateColumns = 'repeat(' + fit(grid, 250, 10) + ', minmax(0, 1fr))';
    grid.replaceChildren(...M.list.map(mixCard));
    grid.hidden = !M.list.length;
    $('mixes-empty').hidden = M.list.length > 0;
    document.querySelectorAll('.mix-note').forEach((e) => { e.hidden = !M.note; e.textContent = M.note || ''; });
    showResults();
    const o = M.open;
    if ((o ? o.id : null) !== mixSeen) {
      if (o && mixSeen === null) $('scroll').scrollTop = 0;
      mixSeen = o ? o.id : null;
      disarm();
      if (o && mixNew) { $('mix-name').value = o.name; $('mix-name').focus(); $('mix-name').select(); }
      mixNew = false;
    }
    if (!o) { mixKey = ''; return; }
    if (!mixNamed()) $('mix-name').value = o.name;
    $('mix-sub').textContent = mixLine(o) + (o.off ? '. ' + plural(o.off, 'song waits', 'songs wait') + ' for a service that is off' : '');
    $('mix-play').disabled = $('mix-shuffle').disabled = o.count <= o.off;
    $('mix-queue').disabled = $('mix-export').disabled = !o.count;
    $('mix-empty').hidden = o.count > 0;
    $('mix-hint').hidden = !o.count;
    renderAdding();
    const key = JSON.stringify([o.id, o.items]);
    if (key === mixKey) return;
    mixKey = key;
    cover($('mix-cover'), o);
    const list = $('mix-list');
    const had = list.contains(document.activeElement) ? Number(document.activeElement.closest('.q-row').dataset.id) : null;
    list.replaceChildren(...o.items.map((it, i) => mixRow(it, i, o.items.length)));
    const want = mixFocus != null ? mixFocus : had;
    mixFocus = null;
    const row = want != null && list.querySelector('.q-row[data-id="' + want + '"] .q-main');
    if (row) row.focus();
  }
  // Add songs / Done on the open mix, and the dock's words on what is going on.
  function renderAdding() {
    const a = adding();
    // The + on each search result says where it adds to.
    if (target() !== mixTarget) { mixTarget = target(); if (R) renderSearch(); }
    const b = $('mix-adding');
    const here = !!(a && M && M.open && a.id === M.open.id);
    b.setAttribute('aria-pressed', here ? 'true' : 'false');
    b.textContent = here ? 'Done adding' : 'Add songs';
    const r = S.mixes && S.mixes.reading;
    const mode = $('mode');
    // A song that plays from another service, or could: the same place says so for a while.
    const e = !r && !a && S.elsewhere && (S.elsewhere.note || (S.elsewhere.looking && { text: 'Looking for "' + S.elsewhere.looking + '" on another service', act: '' }));
    mode.classList.toggle('note', !!e);
    mode.hidden = !a && !r && !e;
    document.querySelector('.dtools').classList.toggle('busy', !!a || !!r || !!e);
    $('mode-end').hidden = !!e && !e.act;
    if (e) {
      delete mode.dataset.svc;
      $('mode-what').textContent = '';
      $('mode-sub').textContent = mode.title = e.text;
      $('mode-end').textContent = e.act === 'undo' ? 'Undo' : 'Pick a match';
      $('mode-end').title = e.act === 'undo' ? 'Not this one: go on with the next song' : 'See the songs that look like it';
      return;
    }
    $('mode-end').title = '';
    if (r) mode.dataset.svc = r.svc; else delete mode.dataset.svc;
    $('mode-what').textContent = r ? r.title || 'This page' : a ? a.name : '';
    $('mode-sub').textContent = r ? (r.total ? r.count + ' of ' + Math.min(r.total, 200) + ' songs' : plural(r.count, 'song', 'songs')) : a ? 'Every + adds here' + (a.n ? ' \u00b7 ' + a.n + ' added' : '') : '';
    mode.title = r ? 'Reading the songs of this page into a new mix' : a ? 'Adding to "' + a.name + '"' : '';
    $('mode-end').textContent = r ? 'Stop' : 'Done';
  }
  // Delete asks once more on the button itself, as clearing the history does.
  let armed = 0;
  function disarm() { clearTimeout(armed); armed = 0; $('mix-delete').textContent = 'Delete'; $('mix-delete').classList.remove('sure'); }

  // The "Add to a mix" list, over the page like the like list.
  let pickShown = false;
  let pickKey = '';
  function renderMixPick() {
    const st = S.mixes || {};
    const box = $('mix-pick');
    box.hidden = !st.pick;
    $('mix-btn').setAttribute('aria-expanded', st.pick ? 'true' : 'false');
    $('mix-btn').classList.toggle('on', !!st.pick);
    if (!st.pick) { if (pickShown) { pickShown = false; $('mp-name').value = ''; $('mix-btn').focus(); } return; }
    const np = S.nowPlaying;
    const can = !!(np && np.canQueue);
    $('mp-title').textContent = can ? 'Add to a mix' : 'Mixes';
    $('mp-for').textContent = can ? [np.title, np.artist].filter(Boolean).join(' \u00b7 ') : np ? 'This song has no link of its own to add.' : 'Play a song to add it to a mix.';
    const p = st.page;
    $('mp-page').hidden = !p;
    if (p) {
      $('mp-page').dataset.svc = p.svc;
      $('mp-page-t').textContent = p.title || 'The page on screen';
      $('mp-page-s').textContent = 'The page on screen' + (p.total ? ' \u00b7 ' + plural(p.total, 'song', 'songs') : '') + (p.total > 200 ? ', the first 200' : '');
    }
    $('mp-status').textContent = (M && M.note) || (M && M.list.length ? '' : 'No mixes yet. Name one above.');
    const list = (M && M.list) || [];
    const key = JSON.stringify([list, st.has, can]);
    if (key !== pickKey) {
      pickKey = key;
      const at = Array.from($('mp-list').children).indexOf(document.activeElement);
      $('mp-list').replaceChildren(...list.map((m) => {
        const inIt = st.has.includes(m.id);
        const b = make('button', 'lp-row' + (inIt ? ' liked' : ''));
        b.type = 'button';
        b.dataset.mix = m.id;
        const c = make('span', 'cover');
        cover(c, m);
        const t = make('span', 't');
        t.append(make('b', '', m.name), make('span', '', plural(m.count, 'song', 'songs')));
        b.append(c, t);
        if (can) b.appendChild(make('span', 'lp-state', inIt ? 'In this mix' : 'Add'));
        b.title = can ? (inIt ? 'Already in ' : 'Add to ') + '"' + m.name + '"' : 'Open "' + m.name + '"';
        b.addEventListener('click', () => {
          if (!can) { post({ cmd: 'mixOpen', id: m.id }); post({ cmd: 'homePanel', open: true }); return; }
          if (!inIt) post({ cmd: 'mixAddPlaying', id: m.id });
        });
        return b;
      }));
      if (at >= 0 && $('mp-list').children[at]) $('mp-list').children[at].focus();
    }
    placeLikePick(box, $('mix-btn'));
    if (!pickShown) { pickShown = true; ($('mp-list').firstElementChild || $('mp-name')).focus(); }
  }
  function pickKeys(e) {
    if (e.key === 'Escape') { e.preventDefault(); post({ cmd: 'mixPick', open: false }); return true; }
    const rows = [$('mp-page')].concat(Array.from($('mp-list').children)).filter((r) => !r.hidden);
    const i = rows.indexOf(document.activeElement);
    if ((e.key === 'ArrowDown' || e.key === 'ArrowUp') && rows.length) {
      e.preventDefault();
      rows[Math.max(0, Math.min(rows.length - 1, i + (e.key === 'ArrowDown' ? 1 : -1)))].focus();
      return true;
    }
    if (e.key === 'Tab') {
      const all = Array.from($('mix-pick').querySelectorAll('button, input')).filter((x) => !x.disabled && x.offsetParent);
      const edge = e.shiftKey ? all[0] : all[all.length - 1];
      if (document.activeElement === edge) { e.preventDefault(); (e.shiftKey ? all[all.length - 1] : all[0]).focus(); return true; }
    }
    return false;
  }
  function wireMixes() {
    const make1 = (from) => { mixNew = true; clearBox(); post({ cmd: 'mixNew', from }); };
    const id = () => M && M.open && M.open.id;
    $('mix-new').addEventListener('click', () => make1());
    $('q-save').addEventListener('click', () => make1('queue'));
    $('mix-import').addEventListener('click', () => post({ cmd: 'mixImport' }));
    $('mix-export').addEventListener('click', () => post({ cmd: 'mixExport', id: id() }));
    $('mix-back').addEventListener('click', () => post({ cmd: 'mixOpen', id: null }));
    $('mix-play').addEventListener('click', () => post({ cmd: 'mixPlay', id: id() }));
    $('mix-shuffle').addEventListener('click', () => post({ cmd: 'mixPlay', id: id(), shuffle: true }));
    $('mix-queue').addEventListener('click', () => { post({ cmd: 'mixQueue', id: id() }); const b = $('mix-queue'); b.textContent = 'Added'; setTimeout(() => { b.textContent = 'Add to queue'; }, 1500); });
    $('mix-adding').addEventListener('click', () => {
      const on = $('mix-adding').getAttribute('aria-pressed') !== 'true';
      post({ cmd: 'mixAdding', id: on ? id() : null });
      if (on) $('q').focus();
    });
    $('mix-delete').addEventListener('click', () => {
      if (armed) { disarm(); post({ cmd: 'mixDelete', id: id() }); $('q').focus(); return; }
      $('mix-delete').textContent = 'Delete this mix?';
      $('mix-delete').classList.add('sure');
      armed = setTimeout(disarm, 4000);
    });
    const name = $('mix-name');
    const keep = () => { const o = M && M.open; if (!o) return; if (name.value.trim() && name.value.trim() !== o.name) post({ cmd: 'mixRename', id: o.id, name: name.value }); else name.value = o.name; };
    name.addEventListener('change', keep);
    name.addEventListener('blur', keep);
    name.addEventListener('keydown', (e) => {
      if (e.key === 'Enter') { e.preventDefault(); name.blur(); }
      if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); name.value = M.open.name; name.blur(); }
    });
    $('mode-end').addEventListener('click', () => {
      elseFrom = $('mode-end');
      const n = S.elsewhere.note;
      post(S.mixes.reading ? { cmd: 'mixReadStop' } : S.mixes.adding ? { cmd: 'mixAdding', id: null } : { cmd: n && n.act === 'undo' ? 'playOnUndo' : 'playOnShow' });
    });
    $('mix-btn').addEventListener('click', () => post({ cmd: 'mixPick', open: !(S && S.mixes && S.mixes.pick) }));
    $('mp-close').addEventListener('click', () => post({ cmd: 'mixPick', open: false }));
    $('mp-page').addEventListener('click', () => { clearBox(); post({ cmd: 'mixFromPage' }); });
    $('mp-form').addEventListener('submit', (e) => {
      e.preventDefault();
      const np = S && S.nowPlaying;
      const can = !!(np && np.canQueue);
      if (!can) clearBox();
      post({ cmd: 'mixNew', name: $('mp-name').value, from: can ? 'playing' : undefined });
      $('mp-name').value = '';
    });
    $('q-undo').addEventListener('click', () => post({ cmd: 'queueRestore' }));
  }

  // ---- queue -------------------------------------------------------------------------------
  // Songs from every service, played in order. The host owns the list; rows only send commands.
  let qKey = '';
  let qFocus = null; // the id to focus again after a redraw (keyboard moves)
  let dragId = null;
  function xIcon() {
    const ns = 'http://www.w3.org/2000/svg';
    const svg = document.createElementNS(ns, 'svg');
    svg.setAttribute('viewBox', '0 0 24 24'); svg.setAttribute('width', '16'); svg.setAttribute('height', '16'); svg.setAttribute('aria-hidden', 'true');
    const p = document.createElementNS(ns, 'path');
    p.setAttribute('d', 'M7 7l10 10M17 7L7 17'); p.setAttribute('stroke', 'currentColor'); p.setAttribute('stroke-width', '2'); p.setAttribute('stroke-linecap', 'round');
    svg.appendChild(p);
    return svg;
  }
  function qRow(it, i, now) {
    const li = make('li', 'q-row' + (now ? ' now' + (it.starting ? ' starting' : '') : ''));
    li.dataset.svc = it.svc;
    li.dataset.id = it.id;
    const main = make('button', 'q-main');
    main.type = 'button';
    const txt = make('span', 'txt');
    const sub = now && it.starting ? 'Starting on ' + label[it.svc] : [it.artist, label[it.svc]].filter(Boolean).join(' · ');
    txt.append(make('span', 't', it.title), make('span', 's', sub));
    main.append(pic(it.svc, it.art), txt);
    li.appendChild(main);
    if (now) {
      main.tabIndex = -1;
      main.setAttribute('aria-label', (it.starting ? 'Starting ' : 'Playing ') + '"' + it.title + '" on ' + label[it.svc]);
      return li;
    }
    main.title = 'Play "' + it.title + '" now';
    main.setAttribute('aria-label', (i + 1) + '. ' + it.title + (it.artist ? ', ' + it.artist : '') + ', ' + label[it.svc] + '. Enter plays it now; Alt and arrow keys move it.');
    main.addEventListener('click', () => post({ cmd: 'queuePlay', id: it.id }));
    main.addEventListener('keydown', (e) => {
      if (!e.altKey || (e.key !== 'ArrowUp' && e.key !== 'ArrowDown')) return;
      e.preventDefault();
      const to = i + (e.key === 'ArrowUp' ? -1 : 1);
      if (to < 0 || to >= S.queue.items.length) return;
      qFocus = it.id;
      post({ cmd: 'queueMove', id: it.id, to });
    });
    const sw = swap('round sm q-x', it.title, it.svc, { from: 'queue', id: it.id });
    if (sw) li.appendChild(sw);
    const x = make('button', 'round sm q-x');
    x.type = 'button';
    x.title = 'Remove "' + it.title + '" from the queue';
    x.setAttribute('aria-label', x.title);
    x.appendChild(xIcon());
    x.addEventListener('click', () => post({ cmd: 'queueRemove', id: it.id }));
    li.appendChild(x);
    wireDrag(li, it.id, (from) => post({ cmd: 'queueMove', id: from, to: i }));
    return li;
  }
  // Drag to reorder: `drop` gets the id of the row let go over this one.
  function wireDrag(li, id, drop) {
    li.draggable = true;
    li.addEventListener('dragstart', (e) => { dragId = id; li.classList.add('dragging'); e.dataTransfer.effectAllowed = 'move'; e.dataTransfer.setData('text/plain', String(id)); });
    li.addEventListener('dragend', () => { dragId = null; li.classList.remove('dragging'); document.querySelectorAll('.q-row.over').forEach((r) => r.classList.remove('over')); });
    li.addEventListener('dragover', (e) => { if (dragId == null) return; e.preventDefault(); li.classList.add('over'); });
    li.addEventListener('dragleave', () => li.classList.remove('over'));
    li.addEventListener('drop', (e) => {
      e.preventDefault();
      li.classList.remove('over');
      if (dragId != null && dragId !== id) drop(dragId);
    });
  }
  function renderQueue() {
    const Q = S.queue || { items: [], open: false };
    const n = Q.items.length;
    const open = !!Q.open;
    $('queue').hidden = !open;
    const lyricsOpen = !!(S.lyrics && S.lyrics.open);
    document.body.classList.toggle('q-beside', (open || lyricsOpen) && !!Q.beside);
    const qb = $('queue-btn');
    qb.classList.toggle('on', open);
    qb.setAttribute('aria-pressed', open ? 'true' : 'false');
    qb.title = n ? 'Queue: ' + plural(n, 'song', 'songs') + ' waiting' : 'Queue';
    qb.setAttribute('aria-label', qb.title);
    const tag = $('queue-count');
    tag.hidden = !n;
    tag.textContent = n > 99 ? '99+' : String(n);
    // In a narrow window the panel covers the page; the scrim behind it closes it.
    if (!(S.likes && S.likes.finder)) $('scrim').hidden = !((open || lyricsOpen) && !Q.beside) && !(S.mixes && S.mixes.pick) && !(S.elsewhere && S.elsewhere.list);
    if (!open) return;
    $('q-count').textContent = n ? plural(n, 'song', 'songs') : '';
    $('q-shuffle').disabled = n < 2;
    $('q-clear').disabled = !n && !Q.note;
    $('q-save').disabled = !n && !Q.now;
    $('q-undo').hidden = !Q.undo;
    $('q-note').hidden = !Q.note;
    $('q-note-t').textContent = Q.note || '';
    $('q-now').hidden = !Q.now;
    $('q-next').hidden = !n || !Q.now;
    $('q-empty').hidden = !!n;
    const key = JSON.stringify([Q.items, Q.now]);
    if (key === qKey) return;
    qKey = key;
    $('q-now-row').replaceChildren(...(Q.now ? [qRow(Q.now, -1, true)] : []));
    const list = $('q-list');
    const hadFocus = list.contains(document.activeElement) ? Number(document.activeElement.closest('.q-row').dataset.id) : null;
    list.replaceChildren(...Q.items.map((it, i) => qRow(it, i, false)));
    const want = qFocus != null ? qFocus : hadFocus;
    qFocus = null;
    const row = want != null && list.querySelector('.q-row[data-id="' + want + '"] .q-main');
    if (row) row.focus();
  }

  // ---- lyrics ------------------------------------------------------------------------------
  // What the playing service lists for its song. Lines with times (Spotify) light up from the
  // dock's own clock and stay in view until the user scrolls; plain text (YouTube Music) is
  // only for reading. The words are set as text and kept nowhere else.
  let L = null;
  let lyKey = -1;
  let lyNow = -1;
  let lyFollowing = true;
  let lyTimer = 0;
  const calm = matchMedia('(prefers-reduced-motion: reduce)');
  const LY_TEXT = {
    nothing: () => 'Play a song to see its lyrics here.',
    ad: () => 'An ad is playing. The lyrics come with the song.',
    loading: () => 'Loading lyrics',
    none: (k) => ({
      ytm: 'YouTube Music has no lyrics for this version of the song. Videos often have none; the album version may.',
      soundcloud: 'SoundCloud does not show lyrics.',
    }[k] || label[k] + ' has no lyrics for this song.'),
    signin: (k) => label[k] + ' shows lyrics only when you are signed in.',
    failed: (k) => "Couldn't read the lyrics from " + label[k] + '.',
  };
  function renderLyrics() {
    const open = !!(S && S.lyrics && S.lyrics.open);
    const was = !$('lyrics').hidden;
    $('lyrics').hidden = !open;
    const b = $('lyrics-btn');
    b.classList.toggle('on', open);
    b.setAttribute('aria-pressed', open ? 'true' : 'false');
    if (!open) { clearTimeout(lyTimer); return; }
    if (!L) return;
    if (L.svc) $('lyrics').dataset.svc = L.svc; else delete $('lyrics').dataset.svc;
    $('ly-for').textContent = [L.title, L.artist].filter(Boolean).join(' \u00b7 ');
    const ready = L.status === 'ready';
    $('ly-scroll').hidden = !ready;
    $('ly-msg').hidden = ready;
    const text = ready ? '' : LY_TEXT[L.status](L.svc);
    if ($('ly-text').textContent !== text) $('ly-text').textContent = text;
    $('ly-open').hidden = L.status !== 'signin';
    $('ly-open').textContent = 'Open ' + (label[L.svc] || '');
    if (!ready) { $('ly-follow').hidden = true; return; }
    if (lyKey !== L.v) {
      lyKey = L.v; lyNow = -1; lyFollowing = true;
      $('ly-credit').textContent = L.credit;
      const box = $('ly-lines');
      box.classList.toggle('timed', L.timed);
      box.replaceChildren(...L.lines.map(([, words], i) => {
        const e = make(words && L.jump ? 'button' : 'p', words ? '' : 'gap', words);
        if (words && L.jump) { e.type = 'button'; e.tabIndex = -1; e.dataset.i = i; }
        return e;
      }));
      const first = box.querySelector('button');
      if (first) first.tabIndex = 0;
      $('ly-scroll').scrollTop = 0;
    }
    if (!was) { lyNow = -1; lyFollowing = true; }
  }
  // Lights the line being sung, then waits for the next one's start.
  function lyFollow() {
    clearTimeout(lyTimer);
    if (!L || !L.timed || $('lyrics').hidden || $('ly-scroll').hidden) { $('ly-follow').hidden = true; return; }
    const np = S && S.nowPlaying;
    if (!np || np.position == null) return;
    const p = np.position + (np.playing ? (performance.now() - posAt) / 1000 : 0);
    let i = -1;
    while (i + 1 < L.lines.length && L.lines[i + 1][0] <= p + 0.02) i++;
    if (i !== lyNow) {
      const box = $('ly-lines');
      if (box.children[lyNow]) { box.children[lyNow].classList.remove('now'); box.children[lyNow].removeAttribute('aria-current'); }
      lyNow = i;
      const row = box.children[i];
      if (row) {
        row.classList.add('now');
        row.setAttribute('aria-current', 'true');
        if (row.dataset.i && !box.contains(document.activeElement)) { const t = box.querySelector('button[tabindex="0"]'); if (t) t.tabIndex = -1; row.tabIndex = 0; }
      }
      if (lyFollowing) lyShow(calm.matches ? 'auto' : 'smooth');
    }
    $('ly-follow').hidden = lyFollowing;
    const next = L.lines[i + 1];
    if (np.playing && next) lyTimer = setTimeout(lyFollow, Math.max(20, Math.min(2000, (next[0] - p) * 1000)));
  }
  // The line being sung, a third of the way down.
  function lyShow(behavior) {
    const row = $('ly-lines').children[Math.max(0, lyNow)];
    const sc = $('ly-scroll');
    if (!row) return;
    const top = row.getBoundingClientRect().top - sc.getBoundingClientRect().top + sc.scrollTop;
    sc.scrollTo({ top: Math.max(0, top - sc.clientHeight / 3), behavior });
  }
  const lyOwnScroll = () => { if (L && L.timed && lyFollowing) { lyFollowing = false; $('ly-follow').hidden = false; } };
  function wireLyrics() {
    const sc = $('ly-scroll');
    const close = () => { post({ cmd: 'lyricsPanel', open: false }); };
    $('lyrics-btn').addEventListener('click', () => post({ cmd: 'lyricsPanel', open: !(S && S.lyrics && S.lyrics.open) }));
    $('ly-close').addEventListener('click', () => { close(); $('lyrics-btn').focus(); });
    $('ly-open').addEventListener('click', () => { if (L && L.svc) post({ cmd: 'show', svc: L.svc }); });
    $('ly-follow').addEventListener('click', () => { lyFollowing = true; $('ly-follow').hidden = true; lyShow(calm.matches ? 'auto' : 'smooth'); });
    sc.addEventListener('wheel', lyOwnScroll, { passive: true });
    sc.addEventListener('touchmove', lyOwnScroll, { passive: true });
    // A press on the scrollbar itself (right of the content).
    sc.addEventListener('pointerdown', (e) => { if (e.target === sc && e.offsetX > sc.clientWidth) lyOwnScroll(); });
    $('ly-lines').addEventListener('click', (e) => {
      const b = e.target.closest('button');
      if (!b || !L) return;
      lyFollowing = true;
      post({ cmd: 'lyricJump', v: L.v, i: Number(b.dataset.i) });
    });
    // One tab stop for the lines; the arrow keys move between them, Enter jumps there.
    sc.addEventListener('keydown', (e) => {
      if (['PageUp', 'PageDown', 'Home', 'End', ' '].includes(e.key) && e.target === sc) { lyOwnScroll(); return; }
      if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
      const all = Array.from($('ly-lines').querySelectorAll('button'));
      const at = all.indexOf(document.activeElement);
      e.stopPropagation(); // not Home's own arrow keys behind the panel
      if (at < 0) { lyOwnScroll(); return; }
      e.preventDefault();
      lyOwnScroll();
      const to = all[Math.max(0, Math.min(all.length - 1, at + (e.key === 'ArrowDown' ? 1 : -1)))];
      all[at].tabIndex = -1; to.tabIndex = 0; to.focus();
    });
  }

  // ---- sleep timer -------------------------------------------------------------------------
  let sleepEnd = 0;
  let sleepPick = 0; // the minutes last picked here, to tick in the menu while that timer runs
  function sleepTick() {
    const sl = (S && S.sleep) || { mode: 'off' };
    const b = $('sleep-btn');
    const tag = $('sleep-left');
    let t = 'Sleep timer';
    if (sl.mode === 'timer') {
      const left = Math.max(0, Math.round((sleepEnd - performance.now()) / 1000));
      const m = Math.ceil(left / 60);
      tag.textContent = m > 1 ? m + ' min' : left + ' s';
      t = 'Sleep timer: pauses in ' + (m > 1 ? m + ' minutes' : left + ' seconds');
    } else if (sl.mode === 'end') {
      tag.textContent = 'Song end';
      t = 'Sleep timer: pauses at the end of this song';
    }
    tag.hidden = sl.mode === 'off';
    b.classList.toggle('on', sl.mode !== 'off');
    b.title = t;
    b.setAttribute('aria-label', t);
  }
  function renderSleep() {
    const sl = S.sleep || { mode: 'off' };
    sleepEnd = sl.mode === 'timer' ? performance.now() + (sl.left || 0) * 1000 : 0;
    sleepTick();
    document.querySelectorAll('#sleep-menu button').forEach((m) => {
      const mins = Number(m.dataset.mins);
      const on = m.dataset.end ? sl.mode === 'end' : mins === 0 ? sl.mode === 'off' : sl.mode === 'timer' && mins === sleepPick;
      m.setAttribute('aria-checked', on ? 'true' : 'false');
    });
  }
  setInterval(() => { if (S && S.sleep && S.sleep.mode === 'timer') sleepTick(); }, 1000);
  const sleepMenu = $('sleep-menu');
  function openSleepMenu() {
    // Inside the dock, where no service page covers it (a menu above the dock was hidden
    // behind the page on screen).
    openVolume(false);
    sleepMenu.hidden = false;
    $('sleep-btn').setAttribute('aria-expanded', 'true');
    const first = sleepMenu.querySelector('button[aria-checked="true"]') || sleepMenu.querySelector('button');
    first.focus();
  }
  function closeSleepMenu(refocus) {
    if (sleepMenu.hidden) return;
    sleepMenu.hidden = true;
    $('sleep-btn').setAttribute('aria-expanded', 'false');
    if (refocus) $('sleep-btn').focus();
  }

  function renderSearch() {
    if (!R) return;
    // A search started elsewhere (Ctrl+K text, the self-test) shows its text in the box.
    const q = $('q');
    if (R.query !== lastQuery) {
      lastQuery = R.query;
      if (document.activeElement !== q && q.value.trim() === '' && R.query) { q.value = R.query; showResults(); }
    }
    const now = cleaned().toLowerCase();
    let totals = { all: 0 };
    for (const k in FILTERS) totals[k] = 0;
    document.querySelectorAll('#results .col').forEach((col) => {
      const svc = col.dataset.svc;
      if (!isOn(svc)) return;
      const side = R[svc];
      for (const h of side.items) { totals.all++; for (const k in FILTERS) if (FILTERS[k].includes(h.kind)) totals[k]++; }
      col.classList.toggle('busy', side.busy || side.status === 'partial');
      col.querySelector('.status').textContent = status(side);
      col.dataset.query = side.query;
      // Results stay up while that service catches up with the typing. They are dimmed only
      // when they no longer match the start of what is typed (text was deleted or changed).
      col.classList.toggle('stale', !!side.items.length && !now.startsWith(side.query.toLowerCase()));
      const shown = side.items.filter(keep);
      // Redraw only when the list itself changed, so artwork does not flicker.
      const hits = col.querySelector('.hits');
      const key = side.id + ' ' + filter + ' ' + target() + ' ' + JSON.stringify(side.items);
      if (hits.dataset.key !== key) {
        const had = hits.contains(document.activeElement) ? Array.prototype.indexOf.call(hits.querySelectorAll('.hit'), document.activeElement) : -1;
        hits.dataset.key = key;
        hits.replaceChildren(...shown.map((h, i) => hitButton(svc, side.id, h, i === 0 && filter === 'all')));
        if (had >= 0) { const all = hits.querySelectorAll('.hit'); if (all.length) all[Math.min(had, all.length - 1)].focus(); }
      }
      const none = col.querySelector('.none');
      none.hidden = !(side.items.length && !shown.length);
      if (!none.hidden) none.textContent = 'No ' + filter + ' in these results.';
    });
    document.querySelectorAll('.chips button').forEach((b) => {
      const k = b.dataset.filter;
      let n = b.querySelector('small');
      if (!n) { n = make('small'); b.appendChild(n); }
      n.textContent = totals[k] ? String(totals[k]) : '';
    });
  }

  // From Home's stats: search every service for `text`, showing one kind of result.
  function lookUp(text, f) {
    const q = $('q');
    q.value = text.replace(/[_]+/g, ' ');
    typed();
    setFilter(f);
    searchNow();
    $('scroll').scrollTop = 0;
    q.focus();
  }

  function setFilter(f) {
    filter = f;
    document.querySelectorAll('.chips button').forEach((b) => b.setAttribute('aria-checked', b.dataset.filter === f ? 'true' : 'false'));
    roving(document.querySelector('.chips'));
    renderSearch();
  }

  // Radio groups (filter chips, This week / All time): one tab stop, the checked option; the
  // arrow keys move the choice, as in any radio group.
  function roving(group) {
    group.querySelectorAll('[role=radio]').forEach((b) => { b.tabIndex = b.getAttribute('aria-checked') === 'true' ? 0 : -1; });
  }
  function wireRadios(group) {
    roving(group);
    group.addEventListener('keydown', (e) => {
      const all = Array.from(group.querySelectorAll('[role=radio]'));
      const i = all.indexOf(document.activeElement);
      if (i < 0) return;
      const step = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[e.key];
      const to = e.key === 'Home' ? 0 : e.key === 'End' ? all.length - 1 : step ? (i + step + all.length) % all.length : -1;
      if (to < 0) return;
      e.preventDefault();
      e.stopPropagation();
      all[to].click();
      all[to].focus();
    });
  }

  // Arrow keys: up and down within a service's list, left and right across to the next one.
  function moveFocus(e) {
    const q = $('q');
    const cols = Array.from(document.querySelectorAll('#results .col:not([hidden])')).map((c) => Array.from(c.querySelectorAll('.hit')));
    const first = () => (cols.find((l) => l.length) || [])[0];
    if (document.activeElement === q) {
      if (e.key === 'ArrowDown' && !$('results').hidden && first()) { e.preventDefault(); first().focus(); }
      return;
    }
    const c = cols.findIndex((l) => l.includes(document.activeElement));
    if (c < 0) return;
    const i = cols[c].indexOf(document.activeElement);
    let target = null;
    if (e.key === 'ArrowDown') target = cols[c][i + 1];
    else if (e.key === 'ArrowUp') target = i === 0 ? q : cols[c][i - 1];
    else if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') {
      const step = e.key === 'ArrowLeft' ? -1 : 1;
      let o = c + step;
      while (cols[o] && !cols[o].length) o += step;
      if (cols[o]) target = cols[o][Math.min(i, cols[o].length - 1)];
    }
    if (target) { e.preventDefault(); target.focus(); target.scrollIntoView({ block: 'nearest' }); }
  }

  // Live search: while you type, the services keep searching for what is typed so far (at most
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
    showResults();
    if (!cleaned()) { clearTimeout(typing); clearTimeout(pause); typing = 0; sent = ''; return; }
    clearTimeout(pause);
    pause = setTimeout(searchNow, PAUSE_MS);
    if (typing) return; // a search for the latest text is already due
    typing = setTimeout(runSearch, Math.max(0, sentAt + LIVE_EVERY_MS - Date.now()));
  }
  function clearBox() {
    const q = $('q');
    q.value = '';
    typed();
    $('scroll').scrollTop = 0;
  }

  // The position bar. While the user drags it, their thumb is the truth.
  let seeking = false;
  function tick() {
    const np = S && S.nowPlaying;
    let p = np ? np.position : null;
    const d = np ? np.duration : null;
    if (np && np.playing && p != null) p += (performance.now() - posAt) / 1000;
    if (p != null && d != null) p = Math.min(p, d);
    const seek = $('seek');
    // An unknown length (live, or not known yet) shows the time so far, not "0:00".
    $('progress').classList.toggle('nolen', !!np && !d);
    $('dur').textContent = d ? fmt(d) : np ? '' : '0:00';
    seek.disabled = !(np && np.canSeek && d);
    if (seek.disabled) seeking = false; // an ad began during a drag
    if (seeking) return;
    $('pos').textContent = fmt(p);
    const v = p != null && d ? Math.min(1000, Math.round((p / d) * 1000)) : 0;
    seek.value = v;
    seek.style.setProperty('--v', v / 10 + '%');
    seek.setAttribute('aria-valuetext', d ? fmt(p) + ' of ' + fmt(d) : fmt(p));
  }
  function wireSeek() {
    const seek = $('seek');
    const len = () => (S && S.nowPlaying && S.nowPlaying.duration) || 0;
    const go = (t) => {
      seeking = false;
      if (!len()) return;
      t = Math.max(0, Math.min(len(), t));
      // Show the new place now; the page confirms it a moment later.
      S.nowPlaying.position = t; posAt = performance.now();
      post({ cmd: 'seek', t });
      tick();
    };
    seek.addEventListener('input', () => {
      seeking = true;
      seek.style.setProperty('--v', seek.value / 10 + '%');
      $('pos').textContent = fmt((seek.value / 1000) * len());
    });
    seek.addEventListener('change', () => go((seek.value / 1000) * len()));
    // Arrow keys move 5 s (the range's own step would be a thousandth of the song).
    seek.addEventListener('keydown', (e) => {
      if (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight') return;
      e.preventDefault();
      e.stopPropagation();
      const np = S && S.nowPlaying;
      if (!np || np.position == null) return;
      const now = np.position + (np.playing ? (performance.now() - posAt) / 1000 : 0);
      go(now + (e.key === 'ArrowRight' ? 5 : -5));
    });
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

  // ---- events ----------------------------------------------------------------------------------
  document.querySelectorAll('.svc').forEach((b) => b.addEventListener('click', () => post({ cmd: 'show', svc: b.dataset.svc })));
  document.querySelectorAll('.mute').forEach((b) => b.addEventListener('click', () => post({ cmd: 'mute', svc: b.dataset.svc })));
  document.querySelectorAll('.vol').forEach(wireVolume);
  // With one service on, the speaker mutes it; with more, it opens the volume center.
  $('vol-btn').addEventListener('click', () => {
    if (S && S.services.length < 2) post({ cmd: 'mute', svc: dockSvc() });
    else openVolume(volCenter.hidden);
  });
  $('vol-btn').addEventListener('wheel', (e) => {
    e.preventDefault();
    const box = S && volCenter.querySelector('.vol[data-svc="' + dockSvc() + '"]');
    if (box) box.nudge(e.deltaY < 0);
  }, { passive: false });
  volCenter.addEventListener('keydown', (e) => { if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); openVolume(false); $('vol-btn').focus(); } });
  document.addEventListener('pointerdown', (e) => { if (!volCenter.contains(e.target) && !$('vol-btn').contains(e.target)) openVolume(false); }, true);
  volCenter.addEventListener('focusout', (e) => { if (e.relatedTarget && !volCenter.contains(e.relatedTarget) && e.relatedTarget !== $('vol-btn')) openVolume(false); });
  window.addEventListener('blur', () => openVolume(false));
  document.querySelectorAll('[data-setting]').forEach((i) => i.addEventListener('change', () => post({ cmd: 'setting', name: i.dataset.setting, value: i.checked })));
  document.querySelectorAll('[data-service]').forEach((i) => i.addEventListener('change', () => post({ cmd: 'service', svc: i.dataset.service, on: i.checked })));
  document.querySelectorAll('[data-home]').forEach((b) => b.addEventListener('click', () => post({ cmd: 'home', svc: b.dataset.home })));
  document.querySelectorAll('.deck').forEach((d) => {
    d.querySelector('.deck-open').addEventListener('click', () => post({ cmd: 'show', svc: d.dataset.svc }));
    d.querySelector('.deck-play').addEventListener('click', () => post({ cmd: 'toggle', svc: d.dataset.svc }));
  });
  document.querySelectorAll('.chips button').forEach((b) => b.addEventListener('click', () => setFilter(b.dataset.filter)));
  document.querySelectorAll('.seg button').forEach((b) => b.addEventListener('click', () => { range = b.dataset.range; renderStats(); }));
  wireRadios(document.querySelector('.chips'));
  wireRadios(document.querySelector('.seg'));
  $('play').addEventListener('click', () => post({ cmd: 'toggle' }));
  $('next').addEventListener('click', () => post({ cmd: 'next' }));
  $('prev').addEventListener('click', () => post({ cmd: 'previous' }));
  $('skip-ad').addEventListener('click', () => post({ cmd: 'skipAd' }));
  wireSeek();
  // Try again: load the service's home page afresh (the same as Settings > Reload).
  $('retry').addEventListener('click', () => S && post({ cmd: 'home', svc: S.shown }));
  document.querySelectorAll('.deck').forEach((d) => d.querySelector('.deck-retry').addEventListener('click', () => post({ cmd: 'home', svc: d.dataset.svc })));
  $('home-btn').addEventListener('click', () => {
    // Home always opens on Home itself, not on the last results.
    clearBox();
    if (M && M.open) post({ cmd: 'mixOpen', id: null });
    if (S && S.homeOpen) { $('q').focus(); } else post({ cmd: 'homePanel', open: true });
  });
  $('settings-btn').addEventListener('click', () => post({ cmd: 'settings', open: !(S && S.settingsOpen) }));
  $('settings-close').addEventListener('click', () => post({ cmd: 'settings', open: false }));
  $('mini-btn').addEventListener('click', () => post({ cmd: 'mini', open: !(S && S.miniOpen) }));
  $('update-btn').addEventListener('click', () => post({ cmd: 'openUpdate' }));
  // Clearing history asks once more on the button itself.
  let clearArmed = 0;
  $('clear-history').addEventListener('click', (e) => {
    const b = e.currentTarget;
    if (clearArmed) { clearTimeout(clearArmed); clearArmed = 0; b.textContent = 'Clear'; post({ cmd: 'clearHistory' }); return; }
    b.textContent = 'Clear all plays?';
    clearArmed = setTimeout(() => { clearArmed = 0; b.textContent = 'Clear'; }, 4000);
  });
  $('search-form').addEventListener('submit', (e) => {
    e.preventDefault();
    searchNow();
  });
  $('q').addEventListener('input', typed);
  // Right-click: the box keeps its own menu; selected text gets a one-item Copy menu; elsewhere
  // nothing (no browser menu with Reload, Print and the like in an app window).
  const copyMenu = $('copy-menu');
  const hideCopy = () => { copyMenu.hidden = true; };
  document.addEventListener('contextmenu', (e) => {
    if (e.target === $('q')) return;
    e.preventDefault();
    const text = String(window.getSelection() || '').trim();
    if (!text) { hideCopy(); return; }
    copyMenu.hidden = false;
    const r = copyMenu.getBoundingClientRect();
    copyMenu.style.left = Math.min(e.clientX, innerWidth - r.width - 4) + 'px';
    copyMenu.style.top = Math.min(e.clientY, innerHeight - r.height - 4) + 'px';
    copyMenu.firstElementChild.focus();
  });
  copyMenu.firstElementChild.addEventListener('click', () => {
    const text = String(window.getSelection() || '').trim();
    if (text) navigator.clipboard.writeText(text).catch(() => document.execCommand('copy'));
    hideCopy();
  });
  document.addEventListener('pointerdown', (e) => { if (!copyMenu.contains(e.target)) hideCopy(); }, true);
  copyMenu.addEventListener('keydown', (e) => { if (e.key === 'Escape') { e.stopPropagation(); hideCopy(); } });
  window.addEventListener('blur', hideCopy);
  Services.wireHearts($('hearts'), post);
  $('lp-close').addEventListener('click', closeLikePick);
  $('scrim').addEventListener('pointerdown', () => {
    if (S && S.elsewhere && S.elsewhere.list) post({ cmd: 'playOnClose' });
    else if (S && S.mixes && S.mixes.pick) post({ cmd: 'mixPick', open: false });
    else if (S && S.likes && S.likes.finder) closeLikePick(); else post({ cmd: S && S.lyrics && S.lyrics.open ? 'lyricsPanel' : 'queuePanel', open: false });
  });
  wireLyrics();
  wireMixes();
  $('play-on').addEventListener('click', () => { elseFrom = $('play-on'); post({ cmd: 'playOn', from: 'playing' }); });
  $('ep-close').addEventListener('click', () => post({ cmd: 'playOnClose' }));
  $('queue-btn').addEventListener('click', () => post({ cmd: 'queuePanel', open: !(S && S.queue && S.queue.open) }));
  $('q-close').addEventListener('click', () => post({ cmd: 'queuePanel', open: false }));
  $('q-shuffle').addEventListener('click', () => post({ cmd: 'queueShuffle' }));
  $('q-clear').addEventListener('click', () => post({ cmd: 'queueClear' }));
  $('q-add').addEventListener('click', () => {
    post({ cmd: 'queueAddPlaying' });
    const b = $('q-add');
    b.classList.remove('flash'); void b.offsetWidth; b.classList.add('flash');
  });
  $('sleep-btn').addEventListener('click', () => { if (sleepMenu.hidden) openSleepMenu(); else closeSleepMenu(true); });
  sleepMenu.querySelectorAll('button').forEach((m) => m.addEventListener('click', () => {
    if (!m.dataset.end) sleepPick = Number(m.dataset.mins);
    post(m.dataset.end ? { cmd: 'sleep', end: true } : { cmd: 'sleep', mins: Number(m.dataset.mins) });
    closeSleepMenu(true);
  }));
  sleepMenu.addEventListener('keydown', (e) => {
    const items = Array.from(sleepMenu.querySelectorAll('button'));
    const i = items.indexOf(document.activeElement);
    if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); closeSleepMenu(true); }
    else if (e.key === 'ArrowRight' || e.key === 'ArrowDown') { e.preventDefault(); items[(i + (e.key === 'ArrowDown' ? 3 : 1)) % items.length].focus(); }
    else if (e.key === 'ArrowLeft' || e.key === 'ArrowUp') { e.preventDefault(); items[(i - (e.key === 'ArrowUp' ? 3 : 1) + items.length) % items.length].focus(); }
    else if (e.key === 'Tab') closeSleepMenu(false);
  });
  document.addEventListener('pointerdown', (e) => { if (!sleepMenu.contains(e.target) && !$('sleep-btn').contains(e.target)) closeSleepMenu(false); }, true);
  window.addEventListener('blur', () => closeSleepMenu(false));
  $('lp-form').addEventListener('submit', (e) => {
    e.preventDefault();
    const f = S && S.likes && S.likes.finder;
    if (f && $('lp-q').value.trim()) post({ cmd: 'likeSong', svc: f.svc, from: f.from, title: f.title, artist: f.artist, q: $('lp-q').value });
  });
  $('lp-tabs').addEventListener('click', (e) => {
    const b = e.target.closest('button');
    const f = S && S.likes && S.likes.finder;
    if (b && f && b.dataset.svc !== f.svc) post({ cmd: 'likeSong', svc: b.dataset.svc, from: f.from, title: f.title, artist: f.artist });
  });
  window.addEventListener('resize', () => { if (!$('like-pick').hidden) placeLikePick(); if (!$('mix-pick').hidden) renderMixPick(); if (!$('else-pick').hidden) renderElsePick(); });
  document.addEventListener('keydown', (e) => {
    if (!$('like-pick').hidden && likePickKeys(e)) return;
    if (!$('mix-pick').hidden && pickKeys(e)) return;
    if (!$('else-pick').hidden && elseKeys(e)) return;
    // Escape inside the side panel closes it.
    if (e.key === 'Escape' && S && S.lyrics && S.lyrics.open && $('lyrics').contains(document.activeElement)) {
      e.preventDefault();
      post({ cmd: 'lyricsPanel', open: false });
      $('lyrics-btn').focus();
      return;
    }
    if (e.key === 'Escape' && S && S.queue && S.queue.open && $('queue').contains(document.activeElement)) {
      e.preventDefault();
      post({ cmd: 'queuePanel', open: false });
      $('queue-btn').focus();
      return;
    }
    if (e.ctrlKey && !e.altKey && !e.shiftKey && (e.key === 'k' || e.key === 'K')) {
      e.preventDefault();
      if (S && S.homeOpen) { $('q').focus(); $('q').select(); } else post({ cmd: 'homePanel', open: true });
      return;
    }
    if (S && S.homeOpen && !S.settingsOpen && ['ArrowDown', 'ArrowUp', 'ArrowLeft', 'ArrowRight'].includes(e.key)) { moveFocus(e); return; }
    if (e.key !== 'Escape' || !S) return;
    if (S.settingsOpen) { post({ cmd: 'settings', open: false }); return; }
    if (!S.homeOpen) return;
    const q = $('q');
    if (document.activeElement !== q && !$('results').hidden) { q.focus(); return; }
    if (q.value) { e.preventDefault(); clearBox(); return; }
    if (M && M.open) { e.preventDefault(); post({ cmd: 'mixOpen', id: null }); return; }
    post({ cmd: 'homePanel', open: false });
  });
  // Shelves show as many items as fit; refit when the window changes size.
  let refit = 0;
  new ResizeObserver(() => { cancelAnimationFrame(refit); refit = requestAnimationFrame(() => { renderHome(); renderMixes(); }); }).observe($('home-body'));

  window.dp = Object.freeze({
    update(state) {
      // Which services there are decides which rows offer another one.
      const on = state.elsewhere.on.join();
      const drawn = onKey === on;
      S = state; onKey = on;
      if (!drawn) { qKey = ''; mixKey = ''; }
      render();
      if (!drawn) { if (H) renderHome(); if (M) renderMixes(); if (R) renderSearch(); }
    },
    search(r) { R = r; renderSearch(); },
    home(h) { H = h; renderHome(); },
    mixes(m) { M = m; renderMixes(); if (S) renderMixPick(); },
    lyrics(l) { L = l; renderLyrics(); lyFollow(); },
  });
  post({ cmd: 'ready' });
})();
