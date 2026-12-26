// SoundCloud specifics. The probes only read the page. search() moves the site's own router to its
// search page and open() presses the site's own play button or link for a result.
// Signed out, SoundCloud plays nothing: its Play buttons open its sign-in form (seen 2026-12-19).
(function () {
  const t = (s) => (s || '').replace(/\s+/g, ' ').trim();
  const bare = (h) => (h || '').split(/[?#]/)[0];
  // /user/track, and not one of the site's own pages or a tab of a user's page (the host checks too).
  const TRACK = /^\/(?!(?:discover|search|you|stream|upload|settings|messages|notifications|charts|pages|tags|stations)\/)[\w-]+\/(?!(?:sets|albums|tracks|popular-tracks|toptracks|likes|reposts|followers|following|comments|spotlight)$)[\w-]+$/;
  const SET = /^\/[\w-]+\/sets\/[\w:-]+$/;
  const USER = /^\/[\w-]+$/;
  const kindOf = (h) => SET.test(h) ? 'playlist' : TRACK.test(h) ? 'song' : USER.test(h) ? 'profile' : 'other';
  // Artwork is a background image, in a size named in its address; lazy ones have none yet.
  const artOf = (el, size) => {
    for (const s of el ? el.querySelectorAll('[style*="background-image"]') : []) {
      const m = /url\(["']?(https?:[^"')]+)/.exec(s.style.backgroundImage || '');
      if (m) return m[1].replace(/-(t\d+x\d+|large|small|badge)\.(jpg|png)$/, '-t' + (size || 200) + 'x' + (size || 200) + '.$2');
    }
    return null;
  };
  // Play buttons say Play, Pause, or Unavailable (a Go+ song on a free account).
  const playIn = (el) => el && el.querySelector('.sc-button-play');
  const label = (b) => t(b && (b.getAttribute('aria-label') || b.title || b.textContent));
  const blocked = (b) => !!b && (b.classList.contains('disabled') || /^unavailable/i.test(label(b)));
  const go = (path) => { history.pushState({}, '', path); dispatchEvent(new PopStateEvent('popstate', { state: {} })); };
  const onHome = () => location.pathname === '/discover' || location.pathname === '/';
  const likeIn = (root) => {
    const b = root && root.isConnected && root.querySelector('button.sc-button-like');
    return b ? { button: b, liked: b.classList.contains('sc-button-selected') || /^unlike/i.test(label(b)) } : null;
  };
  // A song row's parts, on a search, user, playlist or library page.
  const TITLE = 'a.soundTitle__title, a.trackItem__trackTitle';
  // A playlist's card holds its first songs in one trackList__item around all of them, each on a
  // line of its own (seen 2026-12-20): that line is the row.
  const ROW = '.compactTrackList__item, .trackList__item, .sound.track, .soundBadgeList__item';
  const song = (row) => {
    const a = row && row.querySelector(TITLE);
    const href = a ? bare(a.getAttribute('href')) : '';
    if (!TRACK.test(href)) return null;
    const by = row.querySelector('.soundTitle__usernameText, .soundTitle__username, .trackItem__username');
    // An album's own rows name no artist: it is on its card or in the page's header.
    const card = by ? null : row.closest('.sound');
    const head = by ? null : (card && card.querySelector('.soundTitle__username, .soundTitle__usernameText')) || document.querySelector('.fullHero .soundTitle__username, .fullHero .soundTitle__usernameText');
    const b = playIn(row);
    return { a, href, title: t(a.textContent), artist: t((by || head || {}).textContent), play: b, off: blocked(b) };
  };

  let playTimer = 0;
  let playSeq = 0;
  let dropped = 0;
  const playing = () => !!(self.playing && self.playing());
  // The Play button of the track page now open: SoundCloud draws that page in a frame of its own
  // (same site, address /n/<user>/<track>); the older page has it in its header. The frame keeps the
  // last track's buttons for most of a second after its address has changed (seen 2026-12-19), so
  // it counts only once it links to this track's own likes and reposts.
  const pageButton = (link) => {
    const f = document.querySelector('iframe.webiIframe:not(.sc-hidden)');
    let d = null;
    try { d = f && f.contentDocument; } catch (_) { d = null; }
    if (d && d.location.pathname === '/n' + link && d.querySelector('a[href*="' + CSS.escape(link) + '/"]')) {
      const b = Array.from(d.querySelectorAll('button')).find((x) => /^(play|pause|unavailable)\b/i.test(label(x)));
      if (b) return b;
    }
    const hero = document.querySelector('.fullHero, .listenHero');
    return hero && location.pathname === link ? playIn(hero) : null;
  };
  // A row of the page in view that holds this very song: its own Play button needs no page move.
  const rowButton = (link) => {
    for (const a of document.querySelectorAll('a.soundTitle__title[href^="' + CSS.escape(link) + '"], a.trackItem__trackTitle[href^="' + CSS.escape(link) + '"]')) {
      if (bare(a.getAttribute('href')) !== link) continue;
      const b = playIn(a.closest(ROW));
      if (b && !blocked(b)) return b;
    }
    return null;
  };
  const badge = () => document.querySelector('.playControls a.playbackSoundBadge__titleLink');
  const badgeLink = () => { const a = badge(); const h = a ? bare(a.getAttribute('href')) : ''; return TRACK.test(h) ? h : null; };

  // The player bar's own button: it always says what the player does ("Play current").
  const barButton = () => document.querySelector('.playControls .playControls__play');
  const barSays = (word) => { const b = barButton(); return !!b && label(b).toLowerCase().startsWith(word); };
  // Watches a start for a few seconds: now and then the site stops a song again within its first
  // second (seen 2026-12-20). Its Play is pressed again then, at most twice, unless the user or
  // Duetport paused it (dropPlay) or used the page. `top`: also move it to its start if the site
  // went on where it was.
  let touched = 0;
  for (const n of ['pointerdown', 'keydown']) document.addEventListener(n, (e) => { if (e.isTrusted) touched = playSeq; }, true);
  const keepUp = (link, me, top) => {
    const t0 = Date.now();
    let still = 0;
    let presses = 0;
    clearInterval(playTimer);
    playTimer = setInterval(() => {
      const now = Date.now();
      if (dropped === me || touched === me || playSeq !== me || now - t0 > 8000 || badgeLink() !== link) { clearInterval(playTimer); return; }
      if (self.adHint()) return;
      const e = self.media && self.media();
      // Near its end the queue may be holding it there: that pause stays.
      if (e && isFinite(e.duration) && e.duration - e.currentTime < 3) { clearInterval(playTimer); return; }
      if (playing() && e) {
        still = 0;
        if (top && e.currentTime > 2 + (now - t0) / 1000) e.currentTime = 0;
        top = false;
        if (now - t0 > 3000 && e.currentTime > 2) clearInterval(playTimer);
      } else if (barSays('play')) {
        if (!still) still = now;
        else if (now - still >= 1000 && presses < 2) { presses++; still = 0; barButton().click(); }
      } else still = 0;
    }, 100);
  };

  const self = {
    // Its pause fades for about 0.17 s first (seen 2026-12-19): asked for early enough to land
    // before the end, not after it.
    holdCut: 0.22,
    // An ad plays before a song, 30 s, in the same player (seen 2026-12-19).
    adHint() { return !!document.querySelector('.is-adPlaying'); },
    // The site's own Skip, if it ever offers one while an ad plays.
    adSkip() {
      const b = document.querySelector('.is-adPlaying .adSkip__button, .is-adPlaying button[class*="skipAd"], .is-adPlaying button[class*="adSkip"]');
      return b && !b.disabled && b.getClientRects().length ? b : null;
    },
    // While an ad plays the bar already names the next song and the media data still the last one:
    // the link counts only for the song the bar names.
    link() {
      const m = navigator.mediaSession && navigator.mediaSession.metadata;
      const a = badge();
      if (!m || !a || this.adHint()) return null;
      const name = t(a.getAttribute('title') || a.textContent);
      return name.includes(t(m.title)) || t(a.textContent).includes(t(m.title)) ? badgeLink() : null;
    },
    // No seek handler here, but the player follows its media element when that is moved (within
    // 0.01 s, seen 2026-12-19); the site's own bar is only good to a pixel.
    canSeek() { const e = self.media && self.media(); return !!e && isFinite(e.duration) && e.duration > 0; },
    // Its player already sends its media element through Web Audio (seen 2026-12-20): the boost
    // takes over at its speakers instead.
    ownAudioGraph: true,
    seek(secs) { const e = self.media(); e.currentTime = Math.min(secs, Math.max(0, e.duration - 0.2)); },
    // SoundCloud shows no lyrics.
    lyrics: { state() { return 'off'; }, isOpen() { return false; }, press() {}, read() { return { lines: [], credit: '' }; } },
    likeNow() { return likeIn(document.querySelector('.playControls .playbackSoundBadge')); },
    likeOf(it) {
      if ((!it.row || !it.row.isConnected) && it.page) {
        const a = document.querySelector('.searchList__item a.soundTitle__title[href^="' + CSS.escape(it.page) + '"]');
        it.row = a && a.closest('.searchList__item');
      }
      return likeIn(it.row);
    },
    // The song the player bar holds already needs no page: the bar's own Play, from the start. Any
    // other: opens the track's page in place, presses that page's own Play button, then steps back
    // to the page the user had (playing goes on).
    play(link) {
      if (!TRACK.test(link)) return;
      const me = ++playSeq;
      const t0 = Date.now();
      clearInterval(playTimer);
      if (badgeLink() === link && barButton()) {
        if (self.adHint()) { if (barSays('play')) barButton().click(); return; } // the song comes after its ad
        const e = self.media && self.media();
        if (e && isFinite(e.duration) && e.currentTime > 2) e.currentTime = 0;
        if (barSays('play')) barButton().click();
        keepUp(link, me, true);
        return;
      }
      let near = rowButton(link);
      let moved = !near && location.pathname !== link;
      const old = moved ? pageButton(location.pathname) : null;
      if (moved) go(link);
      let pressed = 0;
      let waits = 0; // since when the button has said Pause
      let adOn = 0; // when a paused ad was set going
      let shut = 0; // since when the track page has offered no Play
      const back = () => { if (moved && playSeq === me && location.pathname === link) history.back(); };
      playTimer = setInterval(() => {
        const waited = Date.now() - t0;
        if (dropped === me || waited > 12000) { clearInterval(playTimer); back(); return; }
        // A paused ad holds every song back (seen 2026-12-20): let it go on, the song comes after it.
        if (pressed && !adOn && self.adHint() && barSays('play')) { adOn = Date.now(); barButton().click(); }
        if (pressed) {
          // Stay until the song (or the ad before it) is up, so the site has taken the press.
          if ((playing() && badgeLink() === link && Date.now() - pressed > 500) || Date.now() - pressed > 4000) { clearInterval(playTimer); back(); keepUp(link, me, false); }
          return;
        }
        // Its row left the page before the press: the song's own page then.
        if (near && !near.isConnected && !rowButton(link)) { near = null; moved = location.pathname !== link; if (moved) go(link); return; }
        if (!near && location.pathname !== link) return;
        const b = near ? (near.isConnected ? near : rowButton(link)) : pageButton(link);
        // Go+ only: say so instead of waiting for a start that cannot come.
        if (b && blocked(b) && b !== old && location.pathname === link) {
          if (!shut) shut = Date.now();
          if (Date.now() - shut > 1200) { clearInterval(playTimer); back(); if (self.cannotPlay) self.cannotPlay(link); }
          return;
        }
        shut = 0;
        if (!b || b.disabled || blocked(b) || (b === old && waited < 1500)) return;
        if (/^pause/i.test(label(b))) {
          // The site is starting it already when its player bar says so too. It can sit silent for
          // some seconds first (seen up to 8 s, 2026-12-19), and a press then would stop it. The
          // track page alone can go on saying Pause for a song that is not playing (seen
          // 2026-12-20): it mostly puts that right within 0.5 s.
          const now = Date.now();
          if (!waits) waits = now;
          if (badgeLink() === link && barSays('pause')) { pressed = now; return; }
          if (now - waits < 2500) return;
        }
        pressed = Date.now();
        b.click();
      }, 100);
    },
    dropPlay() { dropped = playSeq; },
    // Home's shelves: playlists and mixes, in the page's order.
    picks() {
      if (!onHome()) return [];
      const out = [];
      const seen = new Set();
      for (const tile of document.querySelectorAll('.playableTile')) {
        const a = tile.querySelector('a.playableTile__mainHeading, a.playableTile__heading, a.playableTile__artworkLink');
        const href = a ? bare(a.getAttribute('href')) : '';
        const title = t((tile.querySelector('.playableTile__mainHeading, .playableTile__heading') || {}).textContent);
        if (!title || !href || seen.has(href)) continue;
        seen.add(href);
        out.push({ kind: kindOf(href), title, subtitle: t((tile.querySelector('.playableTile__usernameHeading') || {}).textContent), art: artOf(tile, 300), href, page: href, a, play: playIn(tile) });
        if (out.length >= 12) break;
      }
      return out;
    },
    signedIn() {
      if (document.querySelector('.header__userNavButton, .header__userNav')) return true;
      if (document.querySelector('.loginButton')) return false;
      return null;
    },
    // The site follows history changes, so this is a same-page move (seen 2026-12-19).
    search(q) {
      const path = '/search?q=' + encodeURIComponent(q);
      if (location.pathname + location.search !== path) go(path);
    },
    collect(q) {
      const here = /^\/search(\/|$)/.test(location.pathname) ? new URLSearchParams(location.search).get('q') : null;
      if (q !== null && here !== q) return { state: 'loading', items: [] };
      const items = [];
      for (const row of document.querySelectorAll('.searchList__item')) {
        const s = song(row);
        if (s) {
          // A song this account cannot play is listed, but not offered to the queue.
          items.push({ kind: 'song', title: s.title, subtitle: s.artist, paid: s.off, art: artOf(row), href: s.off ? null : s.href, page: s.href, a: s.a, row, play: s.off ? null : s.play });
        } else {
          const a = row.querySelector('a.soundTitle__title, .userItem__title a, a.userItem__coverArt');
          const href = a ? bare(a.getAttribute('href')) : '';
          const name = row.querySelector('.userItem__title a, .userItem__title') || a;
          const title = t((name || {}).textContent);
          if (!href || !title) continue;
          items.push({ kind: kindOf(href), title, subtitle: t((row.querySelector('.soundTitle__usernameText') || {}).textContent), art: artOf(row), href, page: href, a, row, play: null });
        }
        if (items.length >= 18) break;
      }
      if (!items.length && document.querySelector('.searchList__empty')) return { state: 'empty', items: [] };
      return { state: items.length ? 'ready' : 'loading', items };
    },
    // A song row of a search, user, playlist or library page, for Duetport's own add button.
    rowAt(el) {
      const row = el && el.closest && el.closest(ROW);
      const s = song(row);
      if (!s || !s.title || s.off) return null;
      const head = /^\/[\w-]+\/sets\//.test(location.pathname) && document.querySelector('.fullHero__artwork, .fullHero');
      return { row, link: s.href, title: s.title, artist: s.artist, art: artOf(row) || (head ? artOf(head) : null) };
    },
    // The playlist or album page on screen. Its rows are drawn as the page is scrolled.
    listPage() {
      if (!/^\/[\w-]+\/sets\/[\w-]+/.test(location.pathname)) return null;
      const list = document.querySelector('.listenDetails .trackList, .l-listen-wrapper .trackList, .trackList');
      if (!list) return null;
      const n = Number(t((document.querySelector('.genericTrackCount__title') || {}).textContent).replace(/\D/g, ''));
      return { title: t((document.querySelector('.fullHero .soundTitle__title') || {}).textContent), total: n || null, rows: () => list.querySelectorAll('.trackList__item') };
    },
    // Songs: the site's own Play button. Everything else: its page.
    open(it) {
      if (it.kind === 'song' && it.play && it.play.isConnected && !blocked(it.play)) { if (!/^pause/i.test(label(it.play))) it.play.click(); return; }
      if (it.kind === 'song' && it.href) { self.play(it.href); return; }
      if (it.page) go(it.page);
    },
  };
  return self;
})()
