// Duetport test fixture: the SoundCloud stand-in, shaped like the real site as seen 2026-12-19.
// What matters for the adapter: one page whose router follows history changes; a player bar that
// names the song and links to it; a track page drawn in a frame of its own, which keeps the last
// track's buttons for a moment after its address has changed; a pause that fades first and
// sometimes empties the player instead of pausing it; ads before a song, with the bar already
// naming the song; Go+ songs whose Play button says Unavailable; a track page that goes on saying
// Pause for a song that was paused since (seen 2026-12-20: the player bar is right); now and then a
// start that stops by itself at once (/fxstops/, once).
(function () {
  'use strict';
  if (new URLSearchParams(location.search).get('svc') !== 'soundcloud') return;
  const { wav, $, asked } = window.__fixtureTools;
  $('svc').textContent = 'SoundCloud stand-in';
  document.title = 'Duetport test fixture (soundcloud)';

  const el = (tag, cls, text, kids) => {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    (kids || []).forEach((c) => e.appendChild(c));
    return e;
  };
  const link = (cls, href, text) => { const a = el('a', cls, text); a.setAttribute('href', href); return a; };
  const artUrl = (n) => 'http://fixture.localhost/art-' + n + '.svg';
  const art = (n) => { const s = el('span', 'image__full'); s.style.backgroundImage = 'url("' + artUrl(n) + '")'; return el('div', 'image', null, [s]); };
  const results = $('results');

  const nav = el('div', 'header__userNav', 'Account');
  $('account').appendChild(nav);
  const signOut = (out) => { nav.className = out ? 'loginButton' : 'header__userNav'; };

  // ---- Songs --------------------------------------------------------------------------------
  const BY = 'Test tones (soundcloud)';
  const songs = new Map(); // address -> { title, n, freq }
  const own = [['fixture01', 'Cloud One', 247], ['fixture02', 'Cloud Two', 262], ['fixture03', 'Cloud Three', 294]].map(([id, title, freq], k) => {
    const path = '/duetport/' + id;
    songs.set(path, { title, n: k + 1, freq });
    return path;
  });
  const song = (path) => songs.get(path) || { title: 'Song ' + path.split('/').pop(), n: 1, freq: 247 };
  const blobs = new Map();
  const srcOf = (path) => { const f = song(path).freq; if (!blobs.has(f)) blobs.set(f, wav(30, f, 0.02)); return blobs.get(f); };

  const liked = new Set();
  const likeButton = (path, extra) => {
    const b = el('button', 'sc-button-like ' + (extra || '') + 'sc-button');
    const show = () => { const on = liked.has(path); b.classList.toggle('sc-button-selected', on); b.title = on ? 'Unlike' : 'Like'; b.setAttribute('aria-label', b.title); };
    show();
    b.addEventListener('click', () => { if (liked.has(path)) { liked.delete(path); unlikes++; } else liked.add(path); setTimeout(show, 150); });
    return b;
  };

  // ---- The player ---------------------------------------------------------------------------
  const audio = new Audio();
  $('player').appendChild(audio);
  const bar = el('div', 'playControls');
  const toggle = el('button', 'playControls__play sc-button-play');
  const drawToggle = () => { toggle.title = (audio.paused ? 'Play' : 'Pause') + ' current'; toggle.setAttribute('aria-label', toggle.title); };
  toggle.addEventListener('click', () => { if (audio.paused) play(); else pause(); });
  const played = new Set();
  $('now').appendChild(bar);
  let now = own[0];
  let inAd = false;
  let pauses = 0;
  let unlikes = 0;
  let plays = 0;
  let empty = false;
  const drawBar = () => {
    const t = link('playbackSoundBadge__titleLink', now + '?in=duetport/sets/fixture', song(now).title);
    t.title = song(now).title;
    bar.replaceChildren(toggle, el('div', 'playbackSoundBadge', null, [t, link('playbackSoundBadge__lightLink', '/duetport', BY), likeButton(now, 'playbackSoundBadge__like ')]));
    $('title').textContent = song(now).title; $('artist').textContent = BY; $('art').src = artUrl(song(now).n);
  };
  const setMeta = () => {
    navigator.mediaSession.metadata = new MediaMetadata({ title: song(now).title, artist: BY, artwork: [{ src: artUrl(song(now).n), sizes: '500x500' }] });
  };
  const play = () => {
    if (empty) { audio.src = srcOf(now); empty = false; }
    const p = audio.play();
    navigator.mediaSession.playbackState = 'playing';
    if (p) p.catch(() => {});
  };
  // It fades for 0.17 s, then pauses; every second time near a song's end the player is emptied
  // instead, which sends no pause event.
  let fading = 0;
  const pause = () => {
    if (fading || audio.paused) return;
    const near = !inAd && audio.duration - audio.currentTime < 2;
    if (near) pauses++;
    fading = setTimeout(() => {
      fading = 0;
      if (near && pauses % 2 === 0) { empty = true; audio.removeAttribute('src'); audio.load(); } else audio.pause();
      navigator.mediaSession.playbackState = 'paused';
    }, 170);
  };
  const start = (path) => {
    if (/fxbroken/.test(path)) return; // never starts, for the queue's failed-start path
    now = path; plays++;
    if (inAd) { drawBar(); drawButtons(); return; }
    const again = played.has(path); played.add(path);
    if (/fxstops/.test(path) && !again) setTimeout(() => audio.pause(), 130);
    drawBar(); setMeta();
    audio.src = srcOf(path); empty = false;
    play();
    drawButtons();
  };
  const step = (d) => { if (!inAd) start(own[(Math.max(0, own.indexOf(now)) + d + own.length) % own.length]); };
  audio.addEventListener('play', () => { $('state').textContent = 'playing'; toggle.classList.add('playing'); drawToggle(); });
  for (const ev of ['pause', 'emptied']) audio.addEventListener(ev, () => { $('state').textContent = 'paused'; toggle.classList.remove('playing'); drawToggle(); setTimeout(drawButtons, 0); });
  audio.addEventListener('ended', () => { if (inAd) afterAd(); else step(1); });
  const ms = navigator.mediaSession;
  ms.setActionHandler('play', play);
  ms.setActionHandler('pause', pause);
  ms.setActionHandler('nexttrack', () => step(1));
  ms.setActionHandler('previoustrack', () => step(-1));

  // An ad: the song stops, the bar keeps its name, and the song goes on afterwards. Paused, it
  // waits; a song asked for meanwhile is named in the bar and plays when the ad has played out.
  let adsDone = 0;
  let afterAd = null;
  const ad = (seconds) => {
    if (inAd) return;
    inAd = true;
    const at = audio.currentTime;
    bar.classList.add('is-adPlaying');
    audio.src = wav(seconds, 660, 0.02);
    play();
    const was = now;
    afterAd = () => {
      inAd = false; adsDone++;
      bar.classList.remove('is-adPlaying');
      setMeta();
      audio.src = srcOf(now);
      audio.currentTime = now === was ? at : 0;
      play();
    };
  };

  // ---- Pages --------------------------------------------------------------------------------
  let page = 'home';
  let searches = 0;
  const setPage = (p) => { page = p; $('page').textContent = 'Page: ' + p; };
  const go = (path) => { history.pushState({}, '', path); route(); };
  const isNow = (path) => path === now && !audio.paused;
  // Every Play button on show says whether its song is the one playing.
  const buttons = new Set();
  function drawButtons() {
    for (const b of buttons) {
      if (!b.isConnected) { buttons.delete(b); continue; }
      const name = isNow(b.path) ? 'Pause' : 'Play';
      b.setAttribute('aria-label', name); b.title = name;
    }
  }
  const playButton = (path, off) => {
    const b = el('a', 'sc-button-play playButton sc-button' + (off ? ' disabled' : ''), '>');
    b.setAttribute('role', 'button');
    b.path = path;
    if (off) { b.title = 'Unavailable'; b.setAttribute('aria-label', 'Unavailable'); return b; }
    b.title = 'Play'; b.setAttribute('aria-label', 'Play');
    b.addEventListener('click', (e) => { e.preventDefault(); e.stopPropagation(); if (path === now && !empty && audio.currentTime > 0) { if (audio.paused) play(); else pause(); } else start(path); });
    buttons.add(b);
    return b;
  };
  const soundItem = (kind, path, title, n, off) => el('li', 'searchList__item', null, [el('div', 'searchItem', null, [el('div', 'sound searchItem__trackItem ' + kind + ' streamContext', null, [
    el('div', 'sound__artwork', null, [art(n)]),
    el('div', 'soundTitle', null, [playButton(path, off), link('soundTitle__username', '/duetport', null), link('soundTitle__title', path + '?si=x', title)]),
    likeButton(path, 'sc-button-medium '),
  ])])]);
  const renderSearch = (q) => {
    results.replaceChildren();
    const wanted = asked(q);
    if (q === 'nothing' || (wanted && wanted.none)) { results.appendChild(el('div', 'searchList__empty', "Sorry we didn't find any results")); return; }
    if (wanted) {
      const p = '/duetport/' + wanted.id;
      songs.set(p, { title: wanted.title, n: 1, freq: 350 });
      const row = soundItem('track', p, wanted.title, 1);
      results.appendChild(el('ul', 'lazyLoadingList__list', null, [row]));
      row.querySelector('.soundTitle__username').appendChild(el('span', 'soundTitle__usernameText', 'Test tones'));
      return;
    }
    const id = (r) => '/duetport/fx' + q.replace(/[^A-Za-z0-9]/g, '').toLowerCase().slice(0, 24) + r;
    const rows = [['one', 'song one', 1], ['plus', 'plus song', 2], ['two', 'song two', 3]].map(([r, name, n]) => { songs.set(id(r), { title: q + ' ' + name, n, freq: 330 + n * 20 }); return [id(r), q + ' ' + name, n, r === 'plus']; });
    liked.add(id('one')); // liked already
    const user = el('li', 'searchList__item', null, [el('div', 'searchItem', null, [el('div', 'userItem', null, [link('userItem__coverArt', '/fxartist', null), el('h2', 'userItem__title', null, [link('', '/fxartist', q + ' artist')])])])]);
    const set = soundItem('playlist', '/duetport/sets/fxset', q + ' set', 2);
    // The first songs of a playlist sit inside its card: one trackList__item around all of them, a
    // line of its own for each, with no artist where it is the card's (seen 2026-12-20).
    const line = (p) => el('li', 'compactTrackList__item', null, [el('div', 'trackItem', null, [art(song(p).n), playButton(p), el('div', 'trackItem__content', null, [link('trackItem__trackTitle', p + '?in=x', song(p).title)])])]);
    set.querySelector('.sound').appendChild(el('div', 'sound__trackList', null, [el('ul', 'trackList__item', null, [own[0], own[1], own[2]].map(line))]));
    const ul = el('ul', 'lazyLoadingList__list', null, [user, ...rows.map(([p, title, n, off]) => soundItem('track', p, title, n, off)), set]);
    results.appendChild(ul);
    ul.querySelectorAll('.soundTitle__username').forEach((a) => a.appendChild(el('span', 'soundTitle__usernameText', BY)));
  };
  const renderHome = () => {
    const items = [['Cloud mix', '/discover/sets/fxmix', 1], ['Home set', '/duetport/sets/fxhome', 2], ['Cloud Two', '/duetport/fixture02', 3], ['Test tones', '/fxartist', 1]];
    results.replaceChildren(el('div', 'mixedModularHome', null, items.map(([title, href, n]) => el('div', 'playableTile', null, [
      el('div', 'playableTile__artwork', null, [art(n)]), link('playableTile__heading playableTile__mainHeading', href, title), el('span', 'playableTile__usernameHeading', 'Made for you'),
    ].concat(/fixture02/.test(href) ? [playButton(href)] : [])))));
    setPage('home');
  };
  const renderSet = () => {
    const rows = [own[0], own[2]].map((p, k) => el('li', 'trackList__item', null, [el('div', 'trackItem', null, [art(song(p).n), playButton(p), el('span', 'trackItem__number', String(k + 1)), link('trackItem__trackTitle', p + '?in=x', song(p).title), likeButton(p)])]));
    const who = link('soundTitle__username', '/duetport', null); who.appendChild(el('span', 'soundTitle__usernameText', BY));
    results.replaceChildren(el('div', 'fullHero', null, [who, el('div', 'fullHero__artwork', null, [art(2)])]), el('ul', 'trackList__list', null, rows));
    setPage('set');
  };
  // A playlist of `n` songs, 30 drawn at first and the rest as the page is scrolled; every tenth is
  // for Go+ only, so its button says Unavailable.
  const renderList = (n) => {
    const row = (k) => {
      const p = '/duetport/fxlist' + String(k).padStart(5, '0');
      songs.set(p, { title: 'List song ' + k, n: k % 3 + 1, freq: 300 });
      return el('li', 'trackList__item', null, [el('div', 'trackItem', null, [art(k % 3 + 1), playButton(p, k % 10 === 0), link('trackItem__username', '/duetport', BY), link('trackItem__trackTitle', p + '?in=x', 'List song ' + k)])]);
    };
    const ul = el('ul', 'trackList__list');
    let done = 0;
    const more = () => { for (const to = Math.min(n, done + 30); done < to;) ul.appendChild(row(++done)); };
    results.replaceChildren(el('div', 'fullHero', null, [link('soundTitle__title', location.pathname, 'Fixture list ' + n), el('div', 'genericTrackCount__title', String(n))]), el('div', 'trackList', null, [ul]));
    more();
    const onScroll = () => {
      if (!ul.isConnected) { removeEventListener('scroll', onScroll, true); return; }
      if (done < n && ul.getBoundingClientRect().bottom < innerHeight + 400) more();
    };
    addEventListener('scroll', onScroll, true);
    setPage('list');
  };
  // The track page's frame: its address changes at once, its buttons most of a second later.
  const frame = document.createElement('iframe');
  frame.className = 'webiIframe sc-hidden';
  frame.hidden = true;
  frame.src = '/n/pages/standby';
  document.querySelector('main').appendChild(frame);
  let framed = 0;
  const renderTrack = (path) => {
    results.replaceChildren();
    setPage('track');
    frame.hidden = false; frame.classList.remove('sc-hidden');
    const win = frame.contentWindow;
    win.history.replaceState({}, '', '/n' + path);
    clearTimeout(framed);
    // Stale from its last visit: the frame says Pause at once and never puts it right.
    const stale = path === now && audio.paused && played.has(path);
    if (stale) frame.contentDocument.body.replaceChildren();
    framed = setTimeout(() => {
      const d = frame.contentDocument;
      if (/fxbroken/.test(path)) { d.body.replaceChildren(); return; }
      // "fxpaid" songs are for Go+ only: the button says Unavailable.
      const b = playButton(path, /fxpaid/.test(path)); const real = d.createElement('button');
      real.path = path; real.setAttribute('aria-label', b.getAttribute('aria-label'));
      if (stale) real.setAttribute('aria-label', 'Pause');
      else if (!/fxpaid/.test(path)) { real.addEventListener('click', () => b.click()); buttons.add(real); }
      const tabs = ['likes', 'reposts'].map((x) => { const a = d.createElement('a'); a.href = 'https://soundcloud.com' + path + '/' + x; a.textContent = x; return a; });
      d.body.replaceChildren(real, ...tabs);
      drawButtons();
    }, 750);
  };
  function route() {
    const at = location.pathname + location.search;
    const p = location.pathname;
    const kind = p === '/' || p === '/discover' ? 'home' : p === '/search' ? 'search' : /\/sets\//.test(p) ? 'set' : /^\/[\w-]+\/[\w-]+$/.test(p) ? 'track' : 'other';
    if (kind !== 'track') { clearTimeout(framed); frame.hidden = true; frame.classList.add('sc-hidden'); }
    if (kind === 'search') searches++;
    setTimeout(() => {
      if (location.pathname + location.search !== at) return;
      if (kind === 'home') renderHome();
      else if (kind === 'search') { setPage('search'); renderSearch(new URLSearchParams(location.search).get('q') || ''); }
      else if (kind === 'set' && /\/fxlist(\d+)$/.test(p)) renderList(Number(/(\d+)$/.exec(p)[1]));
      else if (kind === 'set') renderSet();
      else if (kind === 'track') renderTrack(p);
      else { setPage('artist'); results.replaceChildren(el('h2', '', 'An artist page')); }
      drawButtons();
    }, kind === 'search' ? 300 : 60);
  }
  addEventListener('popstate', route);
  document.addEventListener('click', (e) => {
    const a = e.target.closest && e.target.closest('a[href]');
    if (!a) return;
    e.preventDefault();
    go(a.getAttribute('href'));
  });

  $('play').addEventListener('click', play);
  $('pause').addEventListener('click', pause);
  $('next').addEventListener('click', () => step(1));
  $('ad').addEventListener('click', () => ad(4));

  audio.src = srcOf(now);
  drawBar(); drawToggle(); setMeta();
  if (location.pathname === '/') renderHome();
  window.__fixture = Object.freeze({ ad, signOut, go, list: (n) => go('/duetport/sets/fxlist' + n), state: () => ({ inAd, adsDone, paused: audio.paused, t: audio.currentTime, page, searches, plays, unlikes, empty, now, at: location.pathname, liked: Array.from(liked) }) });
})();
