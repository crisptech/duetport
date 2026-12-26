// Duetport test fixture: behaves like a music service for the adapter. Three short quiet tracks,
// Media Session metadata and handlers, and a fake ad shaped like each real service's ads
// (YouTube Music: `ad-showing` class and an advertiser as artist; Spotify: "Advertisement", no artist).
(function () {
  'use strict';
  const svc = new URLSearchParams(location.search).get('svc') === 'spotify' ? 'spotify' : 'ytm';
  const $ = (id) => document.getElementById(id);
  // A quiet sine tone as a WAV blob (8 kHz mono 16-bit), so WebView2 sees real audio.
  const wav = (seconds, freq, amp) => {
    const rate = 8000, n = Math.floor(seconds * rate);
    const buf = new ArrayBuffer(44 + n * 2), v = new DataView(buf);
    const str = (o, s) => { for (let i = 0; i < s.length; i++) v.setUint8(o + i, s.charCodeAt(i)); };
    str(0, 'RIFF'); v.setUint32(4, 36 + n * 2, true); str(8, 'WAVE'); str(12, 'fmt ');
    v.setUint32(16, 16, true); v.setUint16(20, 1, true); v.setUint16(22, 1, true);
    v.setUint32(24, rate, true); v.setUint32(28, rate * 2, true); v.setUint16(32, 2, true); v.setUint16(34, 16, true);
    str(36, 'data'); v.setUint32(40, n * 2, true);
    for (let i = 0; i < n; i++) v.setInt16(44 + i * 2, Math.round(Math.sin((2 * Math.PI * freq * i) / rate) * amp * 32767), true);
    return URL.createObjectURL(new Blob([buf], { type: 'audio/wav' }));
  };
  // "broken ..." songs never start here, and asked for by title and artist (a lookup from another
  // service) the stand-ins know them: "top" songs only as a live recording, "two" songs not at
  // all, the rest under their own name.
  const asked = (q) => {
    const m = /^(broken .+?) Test tones/i.exec(q);
    if (!m) return null;
    const name = m[1];
    return { none: /two/.test(name), title: /top/.test(name) ? name + ' (Live)' : name, id: 'fxelse' + name.replace(/[^A-Za-z0-9]/g, '').slice(6, 24) };
  };
  // SoundCloud's stand-in is a page of its own, in soundcloud.js.
  window.__fixtureTools = { wav, $, asked };
  if (new URLSearchParams(location.search).get('svc') === 'soundcloud') return;

  $('svc').textContent = svc === 'spotify' ? 'Spotify stand-in' : 'YouTube Music stand-in';
  document.title = 'Duetport test fixture (' + svc + ')';

  // Signed-in markers the adapters look for.
  const acc = svc === 'spotify' ? document.createElement('a') : document.createElement('ytmusic-settings-button');
  if (svc === 'spotify') acc.setAttribute('data-testid', 'user-widget-link');
  else acc.appendChild(document.createElement('img'));
  $('account').appendChild(acc);

  const tracks = [
    { title: 'Fixture One', freq: 330 }, { title: 'Fixture Two', freq: 392 }, { title: 'Fixture Three', freq: 440 },
  ].map((t, i) => Object.assign(t, {
    id: 'fixture0' + (i + 1),
    artist: 'Test tones (' + svc + ')', album: 'Duetport fixtures',
    src: wav(30, t.freq, 0.02), art: 'http://fixture.localhost/art-' + (i + 1) + '.svg',
  }));

  const audio = new Audio();
  audio.preload = 'auto';
  $('player').appendChild(audio);
  let i = 0;
  let inAd = false;
  let adTimer = 0;
  // The playing item's id, as each site exposes it: YouTube Music's player element answers
  // getVideoData(); Spotify's now-playing bar holds it in the data it is drawn from.
  let playingId = tracks[0].id;
  const player = document.createElement('div');
  player.id = 'movie_player';
  player.getVideoData = () => ({ video_id: playingId });
  const npw = document.createElement('div');
  // Renamed by Spotify on 2026-12-19 (was now-playing-widget).
  npw.setAttribute('data-testid', 'now-playing-widget-v2');
  const npLink = document.createElement('a');
  npLink.setAttribute('data-testid', 'context-item-link');
  npw.appendChild(npLink);
  $('now').append(player, npw);

  // Likes, shaped like each site's (seen 2026-12-17). YouTube Music: a
  // ytmusic-like-button-renderer with like-status, Like first (pressing it again undoes the
  // like). Spotify: the only button with aria-checked; pressing it while checked opens an
  // "Add to playlist" dialog (counted in `dialogs`) instead of unliking. Liked songs by title.
  const liked = new Set();
  let dialogs = 0;
  const ytmLike = (title) => {
    const r = el('ytmusic-like-button-renderer', { 'like-status': liked.has(title) ? 'LIKE' : 'INDIFFERENT' }, null, [
      el('button', { 'aria-label': 'Like', 'aria-pressed': String(liked.has(title)) }, 'Like'), el('button', { 'aria-label': 'Dislike' }, 'Dislike'),
    ]);
    r.firstChild.addEventListener('click', (e) => {
      e.stopPropagation();
      if (liked.has(title)) liked.delete(title); else liked.add(title);
      const on = liked.has(title);
      setTimeout(() => { r.setAttribute('like-status', on ? 'LIKE' : 'INDIFFERENT'); r.firstChild.setAttribute('aria-pressed', String(on)); }, 150);
    });
    return r;
  };
  const spotifyLike = (title) => {
    const b = el('button', { 'aria-checked': String(liked.has(title)), 'aria-label': liked.has(title) ? 'Add to playlist' : 'Add to Liked Songs' }, '+');
    b.addEventListener('click', (e) => {
      e.stopPropagation();
      if (liked.has(title)) { dialogs++; return; }
      liked.add(title);
      setTimeout(() => { b.setAttribute('aria-checked', 'true'); b.setAttribute('aria-label', 'Add to playlist'); }, 150);
    });
    return b;
  };
  // YouTube Music's player since 2026-12: ytmusic-miniplayer, whose like is YouTube's own
  // toggle (like-button-view-model, aria-pressed) instead of a like-status renderer.
  const ytmToggle = (title) => {
    const b = el('button', { 'aria-pressed': String(liked.has(title)), 'aria-label': 'like this video' }, 'Like');
    b.addEventListener('click', (e) => {
      e.stopPropagation();
      if (liked.has(title)) liked.delete(title); else liked.add(title);
      const on = liked.has(title);
      setTimeout(() => b.setAttribute('aria-pressed', String(on)), 150);
    });
    return el('like-button-view-model', {}, null, [b]);
  };
  const likeFor = (title) => (svc === 'spotify' ? spotifyLike(title) : ytmLike(title));
  const playerBar = document.createElement('ytmusic-miniplayer');
  if (svc === 'ytm') $('now').appendChild(playerBar);
  const showLike = (title) => {
    if (svc === 'ytm') playerBar.replaceChildren(ytmToggle(title));
    else { const old = npw.querySelector('button[aria-checked]'); if (old) old.remove(); npw.appendChild(spotifyLike(title)); }
  };

  const setMeta = (m) => {
    navigator.mediaSession.metadata = new MediaMetadata({
      title: m.title, artist: m.artist, album: m.album || '',
      artwork: m.art ? [{ src: m.art, sizes: '300x300', type: 'image/svg+xml' }] : [],
    });
    $('title').textContent = m.title; $('artist').textContent = m.artist;
    $('art').src = m.art || 'art-ad.svg';
    playingId = m.id || 'fixtureads';
    // The bar links the album only; the track's address is in the data it is drawn from.
    npLink.setAttribute('href', '/album/fixturealbum');
    npw.__reactProps$fixture = { children: [null, { props: { uri: (m.title === 'Advertisement' ? 'spotify:ad:' : 'spotify:track:') + playingId } }] };
    npLink.textContent = m.title;
    // No like button during an ad, as on the sites.
    if (m.artist === 'Example Advertiser' || m.title === 'Advertisement') { playerBar.replaceChildren(); const b = npw.querySelector('button[aria-checked]'); if (b) b.remove(); } else { showLike(m.title); songLyrics(m.title); }
  };

  // ---- Lyrics, shaped like each site's (seen 2026-12-19) ------------------------------------
  // YouTube Music: the second tab of the player page, plain text with a source. A moment after a
  // song change the tab switches off for a song without lyrics, while the last song's words stay.
  // Spotify: a button in the player bar opens a side panel of rows that carry their start time in
  // the data they are drawn from; a click on a row moves the song there. Another page closes the
  // panel and going back opens it again. "Fixture Three" has no lyrics. The words are made up.
  const VERSES = ['A quiet tone to start the day', 'The needle finds its way', 'Two rooms, one door between', 'The softest hum you have ever seen', 'Count the seconds, let them go', 'Left is fast and right is slow', 'Nobody sings this but the machine', 'Green light, red light, in between', 'Hold the note a little more', 'Then close the door'];
  const hasLyrics = (title) => !/three$/i.test(title);
  const versesOf = (title) => { const n = Array.from(title).reduce((a, c) => a + c.charCodeAt(0), 0); return VERSES.map((_, j) => VERSES[(j * 3 + n) % VERSES.length]).concat('This was ' + title); };
  const CREDIT = 'Stand-in lyrics, written for Duetport';
  let lyTitle = '';
  let lyPresses = 0;
  let lyRestarts = 0;
  let songLyrics = () => {};
  let leftOpen = () => {}; // the lyrics left open, holding an older song's words
  if (svc === 'ytm') {
    const tab = (name, on) => { const x = document.createElement('tp-yt-paper-tab'); x.textContent = name; x.setAttribute('aria-selected', String(on)); x.setAttribute('aria-disabled', 'false'); return x; };
    const tabs = [tab('Up next', true), tab('Lyrics', false), tab('Related', false)];
    const pp = document.createElement('ytmusic-player-page');
    const body = document.createElement('ytmusic-tab-renderer');
    const shelf = document.createElement('ytmusic-description-shelf-renderer');
    const words = document.createElement('div'); words.className = 'description';
    const foot = document.createElement('div'); foot.className = 'footer';
    shelf.append(words, foot); body.appendChild(shelf); pp.append(...tabs, body);
    document.querySelector('main').appendChild(pp);
    const selected = () => tabs[1].getAttribute('aria-selected') === 'true';
    const fill = () => { if (selected() && hasLyrics(lyTitle)) { words.textContent = versesOf(lyTitle).join('\r\n'); foot.textContent = CREDIT; } };
    tabs.forEach((x, k) => x.addEventListener('click', () => {
      if (x.getAttribute('aria-disabled') === 'true') return;
      lyPresses++;
      tabs.forEach((y) => y.setAttribute('aria-selected', String(y === x)));
      if (k === 1) { body.setAttribute('page-type', 'MUSIC_PAGE_TYPE_TRACK_LYRICS'); setTimeout(fill, 160); } else body.removeAttribute('page-type');
    }));
    leftOpen = (title) => {
      tabs.forEach((y, k) => y.setAttribute('aria-selected', String(k === 1)));
      body.setAttribute('page-type', 'MUSIC_PAGE_TYPE_TRACK_LYRICS');
      words.textContent = versesOf(title).join('\n');
    };
    songLyrics = (title) => { lyTitle = title; setTimeout(() => { if (lyTitle !== title) return; tabs[1].setAttribute('aria-disabled', String(!hasLyrics(title))); setTimeout(fill, 50); }, 450); };
  } else {
    const b = document.createElement('button');
    b.setAttribute('data-testid', 'lyrics-button'); b.setAttribute('aria-pressed', 'false'); b.textContent = 'Lyrics';
    npw.after(b);
    const panel = document.createElement('aside');
    document.body.appendChild(panel);
    const npv = document.createElement('div'); npv.setAttribute('data-testid', 'lyrics-npv-section');
    const rowFor = (text, start) => {
      const r = document.createElement('div');
      r.setAttribute('data-testid', 'lyrics-line'); r.textContent = text;
      r.__reactFiber$fixture = { memoizedProps: {}, return: { memoizedProps: { start } } };
      r.addEventListener('click', () => { audio.currentTime = start / 1000; });
      return r;
    };
    npv.appendChild(rowFor('A preview line', 0)); document.body.appendChild(npv);
    const openAt = Object.create(null);
    // The position slider: milliseconds, in steps of 5 s.
    const bar = document.createElement('div'); bar.setAttribute('data-testid', 'playback-progressbar');
    const range = document.createElement('input');
    Object.assign(range, { type: 'range', min: 0, max: 30000, step: 5000 });
    range.addEventListener('change', () => { audio.currentTime = Number(range.value) / 1000; });
    bar.appendChild(range); b.after(bar);
    const draw = () => {
      const on = !!openAt[location.pathname];
      b.setAttribute('aria-pressed', String(on));
      if (!on || !hasLyrics(lyTitle)) { panel.replaceChildren(); return; }
      const foot = document.createElement('div'); foot.textContent = CREDIT;
      panel.replaceChildren(rowFor('', 0), ...versesOf(lyTitle).map((v, j) => rowFor(v, 1000 + j * 2000)), foot);
    };
    b.addEventListener('click', () => {
      lyPresses++; openAt[location.pathname] = !openAt[location.pathname]; setTimeout(draw, 120);
      // On a track page the site started by itself, this starts the song over.
      if (/autoplay_ok/.test(location.search)) { lyRestarts++; setTimeout(() => { audio.currentTime = 0; }, 400); }
    });
    window.addEventListener('popstate', () => { if (location.pathname.startsWith('/track/') && !document.querySelector('[data-track="' + location.pathname.slice(7) + '"]')) openAt[location.pathname] = false; draw(); });
    songLyrics = (title) => { lyTitle = title; setTimeout(() => { if (lyTitle !== title) return; b.disabled = !hasLyrics(title); draw(); }, 200); };
  }
  // For the self-test: whether the site's own lyrics are open, how often they were pressed.
  const lyricsState = () => {
    const x = document.querySelectorAll('tp-yt-paper-tab')[1] || document.querySelector('[data-testid="lyrics-button"]');
    return { open: x.getAttribute('aria-selected') === 'true' || x.getAttribute('aria-pressed') === 'true', presses: lyPresses, restarts: lyRestarts };
  };
  const signOut = (out) => { acc.setAttribute('data-testid', out ? 'login-button' : 'user-widget-link'); };

  const load = (k, autoplay) => {
    i = (k + tracks.length) % tracks.length;
    const t = tracks[i];
    audio.src = t.src;
    setMeta(t);
    if (autoplay) audio.play();
  };
  const show = () => { $('state').textContent = audio.paused ? 'paused' : 'playing'; };
  audio.addEventListener('play', show);
  audio.addEventListener('pause', show);
  audio.addEventListener('ended', () => { if (!inAd) load(i + 1, true); });

  const ms = navigator.mediaSession;
  ms.setActionHandler('play', () => audio.play());
  ms.setActionHandler('pause', () => audio.pause());
  ms.setActionHandler('nexttrack', () => { if (!inAd) load(i + 1, true); });
  ms.setActionHandler('previoustrack', () => { if (!inAd) load(i - 1, true); });
  // Like the real sites: YouTube Music's page takes seeks, Spotify's clears its seek handlers.
  if (svc === 'ytm') ms.setActionHandler('seekto', (d) => { audio.currentTime = d.seekTime; }); // also in an ad: Duetport must not ask

  // Fake ad: pauses the song, plays an ad-shaped item for `seconds`, then resumes the song.
  // `skippable` (YouTube Music only): a Skip button shows after 1.5 s, like YouTube's own, and
  // ends the ad when pressed. 'strict': the button only takes a real (trusted) click, as YouTube's
  // own button was seen to do, so a scripted press does nothing.
  let skipTimer = 0;
  let skipped = 0;
  const ad = (seconds, skippable) => {
    if (inAd) return;
    inAd = true;
    const resumeAt = audio.currentTime;
    const song = i;
    audio.src = wav(seconds, 660, 0.02);
    const end = () => {
      clearTimeout(adTimer); clearTimeout(skipTimer);
      if (!inAd) return;
      inAd = false;
      document.body.classList.remove('ad-showing');
      for (const id of ['ad-hint', 'ad-skip']) { const h = document.getElementById(id); if (h) h.remove(); }
      load(song, false);
      audio.currentTime = resumeAt;
      audio.play();
    };
    if (svc === 'spotify') {
      setMeta({ title: 'Advertisement', artist: '' });
      const hint = document.createElement('a');
      hint.setAttribute('data-testid', 'context-item-info-ad-title');
      hint.id = 'ad-hint';
      document.body.appendChild(hint);
    } else {
      setMeta({ title: 'Fixture sponsor', artist: 'Example Advertiser' });
      document.body.classList.add('ad-showing');
      if (skippable) {
        skipTimer = setTimeout(() => {
          const b = document.createElement('button');
          b.id = 'ad-skip';
          b.className = 'ytp-skip-ad-button';
          b.innerHTML = '<span>Skip</span><svg viewBox="0 0 24 24" width="24" height="24"><path fill="white" d="M3 4L18 12L3 20zM19 4h2v16h-2z"/></svg>';
          b.style.opacity = '0.3'; // YouTube fades its own after a few seconds
          b.addEventListener('click', (e) => { if (skippable === 'strict' && !e.isTrusted) return; skipped++; end(); });
          $('now').appendChild(b);
        }, 1500);
      }
    }
    audio.play();
    clearTimeout(adTimer);
    adTimer = setTimeout(end, seconds * 1000);
  };

  $('play').addEventListener('click', () => audio.play());
  $('pause').addEventListener('click', () => audio.pause());
  $('next').addEventListener('click', () => { if (!inAd) load(i + 1, true); });
  $('ad').addEventListener('click', () => ad(4));

  // ---- Search, shaped like each real site's search page (as seen 2026-12-16) ----------------
  // YouTube Music: a search box that submits on a keypress Enter, results in a
  // ytmusic-search-page with a top card and rows. Spotify: the router follows history changes
  // to /search/<q>, results in data-testid shelves. The query "nothing" finds nothing.
  let page = 'home';
  let searches = 0;
  // Search results' own ids and titles, so a result started by its link (the queue) plays
  // under its own title and id, as on the real sites.
  const known = Object.create(null);
  const playTitle = (title, id) => {
    if (inAd) return;
    i = 0; audio.src = tracks[0].src;
    setMeta({ title, artist: 'Search result (' + svc + ')', album: '', art: tracks[0].art, id: id || 'fixturesearch' });
    audio.play();
  };
  // Any id plays, as on the real sites; one this page has not listed gets a stand-in title.
  // "fxbroken..." ids never start, for the queue's failed-start path.
  // Song ids for one query's results: "fx" + the query's letters and digits + the row.
  const idsFor = (q, ...rows) => rows.map((r) => 'fx' + q.replace(/[^A-Za-z0-9]/g, '').slice(0, 24) + r);
  const playLink = (id) => {
    if (/^fxbroken/.test(id)) return;
    if (tracks.some((x) => x.id === id)) playId(id); else playTitle(known[id] || 'Song ' + id, id);
  };
  const playId = (id) => {
    const k = tracks.findIndex((x) => x.id === id);
    if (k >= 0 && !inAd) load(k, true);
  };
  const el = (tag, attrs, text, kids) => {
    const e = document.createElement(tag);
    for (const k in attrs || {}) e.setAttribute(k, attrs[k]);
    if (text != null) e.textContent = text;
    (kids || []).forEach((c) => e.appendChild(c));
    return e;
  };
  const art = (n) => el('img', { src: 'http://fixture.localhost/art-' + n + '.svg', alt: '' });
  const setPage = (p) => { page = p; $('page').textContent = 'Page: ' + p; };
  const results = $('results');

  const renderYtm = (q) => {
    results.replaceChildren();
    const sp = el('ytmusic-search-page');
    const own = asked(q);
    if (own && !own.none) {
      known[own.id] = own.title;
      sp.appendChild(el('ytmusic-responsive-list-item-renderer', {}, null, [
        art(1), el('div', { class: 'title' }, null, [el('a', { href: 'watch?v=' + own.id, 'data-title': own.title }, own.title)]),
        el('div', { class: 'secondary-flex-columns' }, null, [el('yt-formatted-string', {}, 'Song • Test tones • Tones • 0:30')]), ytmLike(own.title),
      ]));
    } else if (q === 'nothing' || own) {
      sp.appendChild(el('ytmusic-message-renderer', {}, 'No results found'));
    } else {
      const card = el('ytmusic-card-shelf-renderer', {}, null, [el('div', { class: 'main-card-container' }, null, [
        el('a', { href: 'watch?v=' + idsFor(q, 'top')[0], 'data-title': q + ' top song' }, null, [art(1)]),
        el('yt-formatted-string', { class: 'title' }, q + ' top song'),
        el('div', { class: 'subtitle' }, 'Song • Test tones • 0:30'),
      ]), ytmLike(q + ' top song')]);
      sp.appendChild(card);
      const [top, one, vid] = idsFor(q, 'top', 'one', 'vid');
      known[top] = q + ' top song'; known[one] = q + ' song one'; known[vid] = q + ' video';
      const rows = [['song one', 'Song • Test tones | 10 plays', 'watch?v=' + one, 2], ['video', 'Video • Test tones • 5 views', 'watch?v=' + vid, 3],
        ['album', 'Album • Test tones • 2026', 'browse/MPREfx', 1], ['artist', 'Artist • 3 listeners', 'channel/UCfx', 2]];
      for (const [name, sub, href, n] of rows) {
        sp.appendChild(el('ytmusic-responsive-list-item-renderer', {}, null, [
          art(n),
          el('div', { class: 'title' }, null, [el('a', { href, 'data-title': q + ' ' + name }, q + ' ' + name)]),
          // "song one" carries YouTube Music's explicit badge.
          el('div', { class: 'badges' }, null, name === 'song one' ? [el('ytmusic-inline-badge-renderer', { class: 'explicit-badge' }, null, [el('yt-icon', { 'aria-label': 'Explicit' })])] : []),
          el('div', { class: 'secondary-flex-columns' }, null, sub.split(' | ').map((s) => el('yt-formatted-string', {}, s))),
        ].concat(name === 'song one' ? [ytmLike(q + ' ' + name)] : [])));
      }
    }
    results.appendChild(sp);
  };
  // Signed in, Spotify shows one mixed list of rows; signed out, shelves. "classic ..." gets the latter.
  // The list fills in two steps, like the real page, so the first rows can be shown before the rest.
  const renderSpotifyRows = (q) => {
    results.replaceChildren();
    const grid = el('div', { role: 'grid' });
    const own = asked(q);
    const [top, one, two] = idsFor(q, 'top', 'one', 'two');
    known[top] = q + ' top song'; known[one] = q + ' song one'; known[two] = q + ' song two';
    const rows = [['top song', '/track/' + top, 'Song', 1], ['song one', '/track/' + one, 'Song', 2], ['song two', '/track/' + two, 'Song', 3], ['album', '/album/fx', 'Album', 3]];
    if (own) { known[own.id] = own.title; rows.splice(0, 4, ['', '/track/' + own.id, 'Song', 1, own.title]); }
    const add = ([name, href, kind, n, full]) => {
      const row = grid.appendChild(el('div', { role: 'row' }, null, [
        el('div', { 'data-testid': 'entity-image' }, null, [art(n)]),
        el('a', { href }, null, [el('span', { 'data-testid': 'title' }, full || q + ' ' + name)]),
        // "song one" carries Spotify's bare "E" tag in its subtitle.
        el('span', { 'data-testid': 'subtitle' }, null, (name === 'song one' ? [el('span', {}, 'E')] : []).concat([el('span', {}, kind), el('a', { href: '/artist/fx' }, 'Test tones')])),
        el('button', { 'aria-label': 'Play ' + q + ' ' + name, 'data-title': q + ' ' + name }, '>'),
      ]));
      // A song row's like button is only drawn while the pointer is over the row (seen
      // 2026-12-18), a moment after it enters, and taken away when it leaves.
      if (kind !== 'Song') return;
      let shown = null;
      row.addEventListener('mouseover', () => { if (!shown) shown = setTimeout(() => { if (shown) row.appendChild(spotifyLike(q + ' ' + name)); }, 120); });
      row.addEventListener('mouseleave', () => { clearTimeout(shown); shown = null; const b = row.querySelector('button[aria-checked]'); if (b) b.remove(); });
    };
    // "song one" is in Liked Songs already.
    liked.add(q + ' song one');
    rows.slice(0, 2).forEach(add);
    results.appendChild(grid);
    setTimeout(() => { if (grid.isConnected) rows.slice(2).forEach(add); }, 600);
  };
  const renderSpotify = (q) => {
    const own = asked(q);
    if (q !== 'nothing' && !/^classic/.test(q) && !(own && own.none)) { renderSpotifyRows(q); return; }
    results.replaceChildren();
    if (q === 'nothing' || own) { results.appendChild(el('h1', {}, 'No results found for "' + q + '"')); return; }
    const [topId, one, two] = idsFor(q, 'top', 'one', 'two');
    known[topId] = q + ' top song'; known[one] = q + ' song one'; known[two] = q + ' song two';
    const top = el('div', { 'data-testid': 'top-result-card' }, null, [
      art(1), el('div', { 'data-encore-id': 'text' }, q + ' top song'),
      el('a', { href: '/track/' + topId }, 'open'), el('a', { href: '/artist/fx' }, 'Test tones'),
      el('button', { 'data-testid': 'play-button', 'data-title': q + ' top song' }, 'Play'),
    ]);
    const tracks2 = el('div', { 'data-testid': 'search-tracks-result' }, null, ['song one', 'song two'].map((name, k) => el('div', { 'data-testid': 'tracklist-row' }, null, [
      el('button', { 'aria-label': 'Play ' + q + ' ' + name, 'data-title': q + ' ' + name }, '>'),
      art(k + 2), el('a', { href: '/track/' + [one, two][k] }, q + ' ' + name), el('a', { href: '/artist/fx' }, 'Test tones'),
    ])));
    const albums = el('section', { 'data-testid': 'albums-search-entity-shelf' }, null, [el('div', { 'data-encore-id': 'card' }, null, [
      art(3), el('a', { href: '/album/fx' }, null, [el('span', { 'data-encore-id': 'cardTitle' }, q + ' album')]),
      el('div', { 'data-encore-id': 'cardSubtitle' }, '2026 • Test tones'),
    ])]);
    results.append(top, tracks2, albums);
  };

  // Home shelves, shaped like each site's home page. YouTube Music: carousel shelves of two-row
  // items; Spotify: cards with a title, a subtitle, a link and (for some) their own Play button.
  const renderHome = () => {
    results.replaceChildren();
    if (svc === 'ytm') {
      const shelf = el('ytmusic-carousel-shelf-renderer');
      const items = [['Fixture Two', 'Song • Test tones', 'watch?v=fixture02', 2], ['Home album', 'Album • Test tones • 2026', 'browse/MPREfxhome', 3],
        ['Fixture mix', 'Playlist • Duetport', 'playlist?list=fxmix', 1], ['Test tones', 'Artist • 3 listeners', 'channel/UCfxtones', 2]];
      for (const [title, sub, href, n] of items) {
        shelf.appendChild(el('ytmusic-two-row-item-renderer', {}, null, [
          art(n),
          el('div', { class: 'title' }, null, [el('a', { href, 'data-title': title }, title)]),
          el('div', { class: 'subtitle' }, sub),
        ]));
      }
      results.appendChild(shelf);
    } else {
      const shelf = el('section', { 'aria-label': 'Made for you' });
      const cards = [['Home album', 'Test tones', '/album/fxhome', 3], ['Daily fixture mix', 'Made for you', '/playlist/fxmix', 1],
        ['Test tones', 'Artist', '/artist/fxtones', 2], ['Fixture Two', 'Test tones', '/track/fixture02', 2]];
      for (const [title, sub, href, n] of cards) {
        shelf.appendChild(el('div', { 'data-encore-id': 'card' }, null, [
          art(n), el('a', { href }, null, [el('span', { 'data-encore-id': 'cardTitle' }, title)]),
          el('div', { 'data-encore-id': 'cardSubtitle' }, sub),
        ]));
      }
      results.appendChild(shelf);
    }
    setPage('home');
  };
  // A playlist page of `n` songs (seen 2026-12-23). YouTube Music: a header that says how many, 100
  // rows at first and the rest when the end is scrolled into view, suggestions below; one song is
  // filed as a podcast episode. Spotify: a list that says how long it is (counting its heading)
  // and draws only the rows near the ones in view.
  const renderList = (n) => {
    const title = 'Fixture list ' + n;
    const id = (k) => 'fxlist' + String(k).padStart(5, '0');
    if (svc === 'ytm') {
      const row = (k) => el('ytmusic-responsive-list-item-renderer', {}, null, [
        art(k % 3 + 1),
        el('div', { class: 'title' }, null, [el('a', { href: k === 2 ? 'podcast/' + id(k) : 'watch?v=' + id(k) + '&list=fx' }, 'List song ' + k)]),
        el('div', { class: 'secondary-flex-columns' }, null, [el('yt-formatted-string', {}, 'Test tones'), el('yt-formatted-string', {}, k === 2 ? 'Dec 1, 2026' : 'Fixture album')]),
        ytmLike('List song ' + k),
      ]);
      const shelf = el('ytmusic-playlist-shelf-renderer');
      let done = 0;
      const more = () => { for (const to = Math.min(n, done + 100); done < to;) shelf.appendChild(row(++done)); };
      const old = el('ytmusic-playlist-shelf-renderer', { hidden: '' }, null, [row(900)]); // an earlier page's, undrawn
      const other = el('ytmusic-shelf-renderer', {}, null, [row(901), row(902)]); // suggestions
      results.replaceChildren(old, el('ytmusic-responsive-header-renderer', {}, null, [el('h1', {}, title), el('p', {}, n + ' songs')]), shelf, other);
      more();
      let due = 0;
      const onScroll = () => {
        if (!shelf.isConnected) { removeEventListener('scroll', onScroll, true); return; }
        if (!due && done < n && other.getBoundingClientRect().top < innerHeight + 200) due = setTimeout(() => { due = 0; more(); }, 250);
      };
      addEventListener('scroll', onScroll, true);
    } else {
      const H = 40;
      const row = (k) => {
        const r = el('div', { role: 'row' }, null, [art(k % 3 + 1), el('a', { href: '/track/' + id(k) }, 'List song ' + k), el('a', { href: '/artist/fx' }, 'Test tones')]);
        const at = el('div', { role: 'presentation', 'aria-rowindex': String(k + 1) }, null, [r]);
        at.style.cssText = 'position:absolute;left:0;right:0;height:' + H + 'px;overflow:hidden;top:' + (k - 1) * H + 'px';
        return at;
      };
      const body = el('div');
      body.style.cssText = 'position:relative;height:' + n * H + 'px';
      const grid = el('div', { role: 'grid', 'aria-rowcount': String(n + 1) }, null, [el('div', { role: 'row', 'aria-rowindex': '1' }, '# Title'), body]);
      const box = el('div', {}, null, [el('div', { 'data-testid': 'entity-header' }, null, [el('h1', {}, title)]), grid]);
      box.style.cssText = 'height:320px;overflow-y:auto';
      const draw = () => {
        const a = Math.max(1, Math.floor(box.scrollTop / H) - 4);
        body.replaceChildren(...Array.from({ length: Math.min(n, a + 18) - a + 1 }, (_, j) => row(a + j)));
      };
      box.addEventListener('scroll', () => requestAnimationFrame(draw));
      results.replaceChildren(box);
      draw();
    }
  };
  const showList = (n) => { history.pushState({}, '', svc === 'ytm' ? '/playlist?list=fxlist' + n : '/playlist/fxlist' + n); setPage('list'); renderList(n); };
  // Spotify's track page: the track and its own Play button in the action bar.
  // Since 2026-12-19 the site starts the track by itself (autoplay_ok=1 in the address, music
  // about a second later). Play pressed before that asks twice: the button then reads Pause while
  // nothing plays. "fxquiet..." ids are not started by the site, only by the button; "fxstops..."
  // ids stop by themselves once, a second in. "fxlate..." ids take nothing the first time they are
  // opened, as a page that is still loading.
  let selfStart = 0;
  let presses = 0;
  const stoppedOnce = new Set();
  const openedOnce = new Set();
  let deaf = false;
  const trackButton = (id) => results.querySelector('button[data-track="' + id + '"]');
  const startTrack = (id) => {
    const b = trackButton(id);
    if (b) b.setAttribute('aria-label', 'Pause');
    playLink(id);
    if (/^fxstops/.test(id) && !stoppedOnce.has(id)) { stoppedOnce.add(id); setTimeout(() => audio.pause(), 1000); }
  };
  const pressTrack = (id) => {
    presses++;
    if (deaf) return;
    const b = trackButton(id);
    if (b.getAttribute('aria-label') === 'Pause') { audio.pause(); b.setAttribute('aria-label', 'Play'); return; }
    if (selfStart) { clearTimeout(selfStart); selfStart = 0; b.setAttribute('aria-label', 'Pause'); return; }
    startTrack(id);
  };
  const renderTrackPage = (id) => {
    results.replaceChildren(el('h2', {}, 'A track page'), el('div', { 'data-testid': 'action-bar-row' }, null, [
      el('button', { 'data-testid': 'play-button', 'data-track': id, 'aria-label': 'Play' }, 'Play'),
    ]));
    setPage('track');
    clearTimeout(selfStart); selfStart = 0;
    deaf = /^fxlate/.test(id) && !openedOnce.has(id);
    openedOnce.add(id);
    if (!deaf && !/^fxquiet/.test(id)) selfStart = setTimeout(() => { selfStart = 0; startTrack(id); }, 1000);
  };

  if (svc === 'ytm') {
    // YouTube Music's app element takes the site's own in-page navigation (seen 2026-12-18):
    // a yt-navigate event to a watch endpoint moves the address and plays it, no reload.
    const app = document.body.appendChild(el('ytmusic-app'));
    app.addEventListener('yt-navigate', (e) => {
      const w = e.detail && e.detail.endpoint && e.detail.endpoint.watchEndpoint;
      if (!w || !w.videoId) return;
      history.pushState({}, '', '/watch?v=' + w.videoId);
      setPage('watch');
      playLink(w.videoId);
    });
    const box = el('ytmusic-search-box', {}, null, [el('input', { placeholder: 'Search (stand-in)' })]);
    box.addEventListener('keypress', (e) => {
      if (e.key !== 'Enter') return;
      const q = box.querySelector('input').value.trim();
      searches++;
      setTimeout(() => {
        history.pushState({}, '', 'service.html?svc=ytm&q=' + encodeURIComponent(q).replace(/%20/g, '+'));
        setPage('search'); renderYtm(q);
      }, 300);
    });
    $('searchbox').appendChild(box);
    // Back: the page of that address again, as the site does.
    window.addEventListener('popstate', () => { if (location.pathname === '/') renderHome(); else if (location.pathname === '/watch') setPage('watch'); });
  } else {
    window.addEventListener('popstate', () => {
      const tr = /^\/track\/(\w+)$/.exec(location.pathname);
      if (tr && trackButton(tr[1])) return; // the page on show already
      if (tr) { history.replaceState({}, '', location.pathname + '?autoplay_ok=1'); const at = location.pathname; setTimeout(() => { if (location.pathname === at) renderTrackPage(tr[1]); }, 300); return; }
      const m = /^\/search\/(.+)$/.exec(location.pathname);
      // Back on the home address: home again, as the site does.
      if (!m) { if (location.pathname === '/') renderHome(); return; }
      searches++;
      const q = decodeURIComponent(m[1]);
      // Draws what the address says once it is drawn, as the site's router does (not a page
      // the user has since moved away from).
      const at = location.pathname;
      setTimeout(() => { if (location.pathname === at) { setPage('search'); renderSpotify(q); } }, 300);
    });
  }
  // The sites' own links and play buttons: songs play, anything else "opens its page" in place.
  results.addEventListener('click', (e) => {
    const tb = e.target.closest('button[data-track]');
    if (tb) { pressTrack(tb.getAttribute('data-track')); return; }
    const b = e.target.closest('button[data-title]');
    if (b) { playTitle(b.getAttribute('data-title')); return; }
    const a = e.target.closest('a[href]');
    if (!a) return;
    e.preventDefault();
    const href = a.getAttribute('href');
    const own = /^watch\?v=(fixture0\d)$/.exec(href) || /^\/track\/(fixture0\d)$/.exec(href);
    if (own) { playId(own[1]); return; }
    if (/^watch/.test(href)) { playTitle(a.getAttribute('data-title') || a.textContent); return; }
    const kind = /album|MPRE/.test(href) ? 'album' : /artist|channel/.test(href) ? 'artist' : 'other';
    history.pushState({}, '', svc === 'spotify' ? href : 'service.html?svc=ytm&page=' + kind);
    setPage(kind);
    results.replaceChildren(el('h2', {}, 'A ' + kind + ' page'));
  });

  // A song that is silent from its start: after ~30 s a hidden page's timers slow down.
  const silent = (seconds) => {
    audio.src = wav(seconds, 440, 0);
    setMeta({ title: 'Silent ending', artist: 'Test tones', album: '', art: tracks[0].art, id: 'fixturesilent' });
    audio.play();
  };
  window.__fixture = Object.freeze({ ad, signOut, silent, list: showList, lyrics: lyricsState, leftOpen: (title) => leftOpen(title), state: () => ({ i, inAd, paused: audio.paused, t: audio.currentTime, page, searches, skipped, presses, liked: Array.from(liked), dialogs }) });
  // A watch address plays that track at once, like the real site; the home address shows home.
  const watching = location.pathname === '/watch' && tracks.findIndex((x) => x.id === new URLSearchParams(location.search).get('v'));
  if (watching !== false && watching >= 0) { load(watching, true); setPage('watch'); } else {
    load(0, false);
    const v = location.pathname === '/watch' && new URLSearchParams(location.search).get('v');
    if (v) { setPage('watch'); playLink(v); }
  }
  if (location.pathname === '/') renderHome();
})();
