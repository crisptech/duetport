// Spotify specifics. The probes only read the page. Ads are also recognised from their metadata
// ("Advertisement", no artist) on the Rust side. search() moves the site's own router to its
// search page and open() presses the site's own play button or link for a result.
(function () {
  const t = (s) => (s || '').replace(/\s+/g, ' ').trim();
  const dots = (s) => s.replace(/\s*•\s*/g, ' · ');
  // Spotify's "E" tag: an image role labelled Explicit, or a bare "E" in the subtitle.
  const isExplicit = (el, sub) => !!(el && el.querySelector('[aria-label="Explicit" i], [title="Explicit" i]'))
    || !!(sub && Array.from(sub.querySelectorAll('span')).some((s) => !s.children.length && t(s.textContent) === 'E'));
  const KIND = { track: 'song', album: 'album', artist: 'artist', playlist: 'playlist', show: 'podcast', episode: 'episode', audiobook: 'audiobook', user: 'profile' };
  const ENTITY = /^\/(track|album|artist|playlist|show|episode|audiobook|user)\//;
  const kindOf = (href) => { const m = ENTITY.exec(href || ''); return m ? KIND[m[1]] : 'other'; };
  const linkOf = (el) => Array.from(el.querySelectorAll('a[href]')).find((a) => ENTITY.test(a.getAttribute('href') || '')) || null;
  const imgOf = (el) => { const i = el.querySelector('img'); return i && /^https?:/.test(i.src) ? i.src : null; };
  const go = (path, instead) => {
    if (instead) history.replaceState({}, '', path); else history.pushState({}, '', path);
    dispatchEvent(new PopStateEvent('popstate', { state: {} }));
  };
  // Shelves on the search page, in the order shown, and how many of each to keep.
  const SHELVES = [['artists', 2], ['albums', 3], ['playlists', 3], ['podcasts', 2], ['episodes', 2], ['audiobooks', 1]];

  const TRACK = /^\/(track|episode)\/[A-Za-z0-9]{6,40}$/;
  // The "Add to Liked Songs" button (seen 2026-12-17, signed in): the only button with
  // aria-checked in a search row and in the now-playing bar. Checked = in Liked Songs (its label
  // then reads "Add to playlist", and pressing it opens that dialog instead of unliking).
  const likeIn = (root) => {
    const b = root && root.isConnected && root.querySelector('button[aria-checked]');
    return b ? { button: b, liked: b.getAttribute('aria-checked') === 'true' } : null;
  };
  // A search row only gets its like button while the pointer is over it (seen 2026-12-18:
  // rows held just Play and More options until a mouseover, then "Add to Liked Songs"). The
  // view is hidden during a like search, so the row is told the pointer came in; that draws
  // the button a moment later and presses nothing. They are let go when the like list closes.
  const hovered = new Map();
  const hover = (row) => {
    const now = Date.now();
    if (now - (hovered.get(row) || 0) < 1000) return;
    hovered.set(row, now);
    for (const type of ['pointerover', 'pointerenter', 'mouseover', 'mouseenter']) {
      const Ev = type.startsWith('pointer') ? PointerEvent : MouseEvent;
      row.dispatchEvent(new Ev(type, { bubbles: type.endsWith('over'), cancelable: true, view: window }));
    }
  };
  const unhover = () => {
    for (const row of hovered.keys()) {
      if (!row.isConnected) continue;
      for (const type of ['pointerout', 'pointerleave', 'mouseout', 'mouseleave']) {
        const Ev = type.startsWith('pointer') ? PointerEvent : MouseEvent;
        row.dispatchEvent(new Ev(type, { bubbles: type.endsWith('out'), cancelable: true, view: window }));
      }
    }
    hovered.clear();
  };
  // The now-playing bar's song (renamed by Spotify on 2026-12-19).
  const WIDGET = '[data-testid="now-playing-widget"], [data-testid="now-playing-widget-v2"]';
  // Since the rename the bar links only the album and the artist. The track's own address is in the
  // data the page draws the bar from (read only).
  const barTrack = () => {
    const w = document.querySelector(WIDGET);
    const key = w && Object.keys(w).find((k) => k.startsWith('__reactProps$'));
    const kids = key && w[key] && w[key].children;
    for (const c of Array.isArray(kids) ? kids.flat() : [kids]) {
      const m = /^spotify:(track|episode):([A-Za-z0-9]{6,40})$/.exec((c && c.props && c.props.uri) || '');
      if (m) return '/' + m[1] + '/' + m[2];
    }
    return null;
  };
  const songNow = () => { const m = navigator.mediaSession && navigator.mediaSession.metadata; return m ? m.title + '|' + m.artist : ''; };
  // The button would pause: it says so, or it says the same as the player bar's does while music plays.
  const pauses = (b, playing) => {
    const label = t(b.getAttribute('aria-label'));
    const bar = document.querySelector('[data-testid="control-button-playpause"]');
    return /^pause\b/i.test(label) || !!(playing && label && bar && t(bar.getAttribute('aria-label')) === label);
  };
  // How long Spotify gets to start a track page by itself before its Play button is pressed.
  const SELF_START_MS = 4000;
  let playTimer = 0;
  let playSeq = 0;
  let wentAt = 0;
  let dropped = 0;
  let away = 0; // the start whose track page is still up (it goes back when the song plays)
  let awayAt = '';
  // Nothing plays this long after a start: the page was not ready for it (seen when Spotify was
  // still loading). Asked for once more, later than the queue's own retry (6 s).
  const AGAIN_MS = 9000;
  const playing = () => !!(self.playing && self.playing());
  const open = (link, again) => {
    if (!TRACK.test(link)) return;
    const sel = 'main [data-testid="action-bar-row"] [data-testid="play-button"]';
    const moved = location.pathname !== link;
    const old = moved ? document.querySelector(sel) : null;
    const before = songNow();
    const was = playing();
    const me = ++playSeq;
    const t0 = Date.now();
    // Started on top of a start that has not stepped back yet: take its place, so that one step
    // back still lands where the page was.
    const upon = !!away && location.pathname === awayAt;
    if (moved) { go(link, upon); wentAt = t0; }
    const leaves = moved || upon;
    if (leaves) { away = me; awayAt = link; }
    clearInterval(playTimer);
    // The site may still be starting it from a moment ago.
    let starts = !moved && t0 - wentAt < SELF_START_MS;
    let asked = false;
    playTimer = setInterval(() => {
      const waited = Date.now() - t0;
      const on = playing() && (!was || songNow() !== before || barTrack() === link);
      if (!asked) {
        const b = location.pathname === link && document.querySelector(sel);
        if (b && (b !== old || waited > 1200)) {
          if (moved && new URLSearchParams(location.search).get('autoplay_ok') === '1') starts = true;
          if (dropped !== me && !pauses(b, playing()) && !on) {
            if (starts && waited < SELF_START_MS) return;
            b.click();
          }
          asked = true;
          // Back to where the page was, sooner when the song is already playing.
          if (leaves) setTimeout(() => {
            if (playSeq === me && location.pathname === link) history.back();
            setTimeout(() => { if (away === me) away = 0; }, 150);
          }, on ? 600 : 1500);
        }
      }
      if (asked && (on || dropped === me)) { clearInterval(playTimer); return; }
      if (waited < AGAIN_MS) return;
      clearInterval(playTimer);
      if (!asked && away === me) away = 0;
      // Not when the user has been busy in the page since.
      if (again && dropped !== me && !(self.touchedAt && self.touchedAt() > t0)) open(link, false);
    }, 250);
  };

  const self = {
    adHint() {
      return !!document.querySelector('[data-testid="context-item-info-ad-title"], [data-testid="ad-link"], [data-testid="advertisement"]');
    },
    // Spotify offers no Skip button on free-tier ads, so there is never one to press.
    adSkip() { return null; },
    // The playing track from the now-playing bar: its own track link, the album link that
    // highlights it (`/album/..?highlight=spotify:track:<id>`), or the bar's own data.
    link() {
      const bar = document.querySelector(WIDGET) || document.querySelector('footer') || document;
      for (const a of bar.querySelectorAll('a[href]')) {
        const href = a.getAttribute('href') || '';
        const path = href.split('?')[0];
        if (TRACK.test(path)) return path;
        const m = /[?&]highlight=spotify:(track|episode):([A-Za-z0-9]{6,40})/.exec(href);
        if (m) return '/' + m[1] + '/' + m[2];
      }
      return barTrack();
    },
    // Spotify offers no seek handler; the player bar's own position slider takes a jump (in ms, its
    // steps of 5 s set aside for a moment), also while paused or hidden (20 of 20, 2026-12-19).
    slider() { return document.querySelector('[data-testid="playback-progressbar"] input[type="range"]'); },
    canSeek() { const b = this.slider(); return !!b && !b.disabled; },
    seek(secs) {
      const bar = this.slider();
      const step = bar.step;
      bar.step = '1';
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(bar, String(Math.round(secs * 1000)));
      for (const e of ['input', 'change']) bar.dispatchEvent(new Event(e, { bubbles: true }));
      bar.step = step;
    },
    // The player bar's Lyrics button opens them in the side panel, with no change of address (seen
    // 2026-12-19, signed in only). It is off for a song without lyrics. Each line's start time is in
    // the data the page draws it from.
    lyrics: {
      button() { return document.querySelector('[data-testid="lyrics-button"]'); },
      // The now-playing view's own short preview of the lyrics is not the list.
      rows() { return Array.from(document.querySelectorAll('[data-testid="lyrics-line"]')).filter((r) => !r.closest('[data-testid="lyrics-npv-section"]')); },
      state() {
        if (self.signedIn() === false) return 'signin';
        const b = this.button();
        if (!b) return null;
        if (b.disabled) return 'off';
        return this.isOpen() ? 'open' : 'closed';
      },
      isOpen() { const b = this.button(); return !!b && b.getAttribute('aria-pressed') === 'true'; },
      // On a track page Spotify started by itself (?autoplay_ok=1), a press on its Lyrics button
      // starts the song over, opening or closing them (seen 2026-12-19). After a start from
      // Duetport, wait for the step back; on a page the user opened, take the mark off first.
      busy() { return !!away; },
      press() {
        const marked = new URLSearchParams(location.search).has('autoplay_ok');
        if (!marked) { this.button().click(); return; }
        history.replaceState(history.state, '', location.pathname);
        dispatchEvent(new PopStateEvent('popstate', { state: history.state }));
        setTimeout(() => {
          const b = this.button();
          if (b && !b.disabled && !away && !new URLSearchParams(location.search).has('autoplay_ok')) b.click();
        }, 300);
      },
      startOf(row) {
        const key = Object.keys(row).find((k) => k.startsWith('__reactFiber$'));
        for (let f = key && row[key], n = 0; f && n < 4; f = f.return, n++) {
          const s = f.memoizedProps && f.memoizedProps.start;
          if (Number.isFinite(s)) return s / 1000;
        }
        return null;
      },
      read() {
        const rows = this.rows();
        let box = rows[0];
        while (box && !box.contains(rows[rows.length - 1])) box = box.parentElement;
        // The credit is the one part of the list that is not a line.
        const rest = box && rows.length > 1 ? Array.from(box.children).filter((c) => !c.matches('[data-testid="lyrics-line"]') && !c.querySelector('[data-testid="lyrics-line"]')) : [];
        return { lines: rows.map((r) => ({ text: t(r.textContent), start: this.startOf(r) })), credit: rest.map((c) => t(c.textContent)).find(Boolean) || '' };
      },
    },
    likeNow() {
      return likeIn(document.querySelector(WIDGET));
    },
    // The row may have been redrawn since it was listed: find it again by its link.
    likeOf(it) {
      if ((!it.row || !it.row.isConnected) && it.href) {
        const a = document.querySelector('main a[href="' + CSS.escape(it.href) + '"]');
        it.row = a && a.closest('[role="row"], [data-testid="tracklist-row"]');
      }
      const l = likeIn(it.row);
      if (!l && it.row && it.row.isConnected) hover(it.row);
      return l;
    },
    likeEnd() { unhover(); },
    // Opens the track's page in place, presses that page's own Play button, then steps back to
    // the page the user had (playing goes on), so a song started from Duetport leaves the
    // Spotify view where it was.
    // Right after the move the previous page's Play button can still be there (the page draws
    // the new one a moment later), and pressing it would start the previous track: a button is
    // taken once it is a new one, or after 1.2 s in case the page reuses it. A step back still
    // pending from an earlier start is dropped.
    // Since 2026-12-19 Spotify starts the track by itself (it adds autoplay_ok=1 to the address):
    // pressing Play as well asks twice, and the player then often hangs at 0:00 or stops after a
    // second. So the button is pressed only when the site does not start it, and never when
    // pressing it would pause.
    play(link) { open(link, true); },
    // Another command, or the user, took over: a start still in progress presses nothing more
    // and is not asked for again (the page still goes back to where it was).
    dropPlay() { dropped = playSeq; },
    // Home's shelves: cards in the page's order, read only while on the home page.
    picks() {
      if (location.pathname !== '/') return [];
      const main = document.querySelector('main');
      if (!main) return [];
      const out = [];
      for (const card of main.querySelectorAll('[data-encore-id="card"]')) {
        const a = linkOf(card);
        const title = t((card.querySelector('[data-encore-id="cardTitle"]') || {}).textContent);
        if (!a || !title) continue;
        const href = a.getAttribute('href');
        out.push({ kind: kindOf(href), title, subtitle: dots(t((card.querySelector('[data-encore-id="cardSubtitle"]') || {}).textContent)), art: imgOf(card), href, a, play: card.querySelector('[data-testid="play-button"]') });
        if (out.length >= 12) break;
      }
      return out;
    },
    signedIn() {
      if (document.querySelector('[data-testid="login-button"]')) return false;
      if (document.querySelector('[data-testid="user-widget-link"]')) return true;
      return null;
    },
    // The web player follows history changes, so this is a same-page move (seen 2026-12-16).
    // Opening a track page starts its song (also on the way back to it).
    selfStarts() { return location.pathname.startsWith('/track/'); },
    search(q, mode) {
      // A song just started from here still has to step back from its page: asked again shortly.
      if (mode !== 'search' && away) throw new Error('busy');
      const path = '/search/' + encodeURIComponent(q);
      if (location.pathname !== path) go(path);
    },
    collect(q) {
      const main = document.querySelector('main');
      if (!main) return { state: 'loading', items: [] };
      if (q !== null) {
        let here = '';
        try { here = decodeURIComponent(location.pathname); } catch (_) { here = location.pathname; }
        if (here !== '/search/' + q) return { state: 'loading', items: [] };
      }
      if (main.querySelector('[data-testid="loading-page"]')) return { state: 'loading', items: [] };
      const items = [];
      // Signed in (seen 2026-12-16): one mixed list in Spotify's own order. Each row has
      // title/subtitle parts, its entity link first, artwork and its own Play button.
      for (const ti of main.querySelectorAll('[data-testid="title"]')) {
        let row = ti.closest('[role="row"]');
        for (let p = ti, i = 0; !row && p && i < 8; i++, p = p.parentElement) if (p.querySelector('[data-testid="entity-image"]')) row = p;
        const a = row && linkOf(row);
        const title = t(ti.textContent);
        if (!a || !title) continue;
        const href = a.getAttribute('href');
        const kind = kindOf(href);
        const sub = row.querySelector('[data-testid="subtitle"]');
        // Artists (or a playlist's owner) are links in the subtitle; else its plain text.
        const people = sub ? Array.from(sub.querySelectorAll('a[href^="/artist/"], a[href^="/user/"], a[href^="/show/"]')).map((x) => t(x.textContent)).filter(Boolean) : [];
        const plain = sub ? Array.from(sub.childNodes).map((n) => t(n.textContent)).filter((s) => s && s !== 'E' && s.toLowerCase() !== kind) : [];
        items.push({ kind, title, subtitle: dots(people.length ? people.join(', ') : plain.join(' • ')), art: imgOf(row), explicit: isExplicit(row, sub), href, a, row, play: row.querySelector('button[aria-label^="Play"]') });
        if (items.length >= 18) break;
      }
      // Signed out: a top result card, a song list and one shelf per kind.
      const top = items.length ? null : main.querySelector('[data-testid="top-result-card"]');
      if (top) {
        const a = linkOf(top);
        const title = t((top.querySelector('[data-encore-id="text"]') || {}).textContent);
        const by = Array.from(top.querySelectorAll('a[href^="/artist/"]')).map((x) => t(x.textContent)).filter((x) => x && x !== title);
        if (title && a) items.push({ kind: kindOf(a.getAttribute('href')), title, subtitle: by.join(', '), art: imgOf(top), explicit: isExplicit(top), href: a.getAttribute('href'), a, play: top.querySelector('[data-testid="play-button"]') });
      }
      for (const row of top ? Array.from(main.querySelectorAll('[data-testid="search-tracks-result"] [data-testid="tracklist-row"]')).slice(0, 4) : []) {
        const a = row.querySelector('a[href^="/track/"]');
        if (!a) continue;
        const by = Array.from(row.querySelectorAll('a[href^="/artist/"]')).map((x) => t(x.textContent)).filter(Boolean);
        items.push({ kind: 'song', title: t(a.textContent), subtitle: by.join(', '), art: imgOf(row), explicit: isExplicit(row), href: a.getAttribute('href'), a, row, play: row.querySelector('button[aria-label^="Play"], [data-testid="play-button"]') });
      }
      for (const [name, n] of top ? SHELVES : []) {
        const shelf = main.querySelector('[data-testid="' + name + '-search-entity-shelf"]');
        if (!shelf) continue;
        for (const card of Array.from(shelf.querySelectorAll('[data-encore-id="card"]')).slice(0, n)) {
          const a = linkOf(card);
          const title = t((card.querySelector('[data-encore-id="cardTitle"]') || {}).textContent);
          if (!a || !title) continue;
          items.push({ kind: kindOf(a.getAttribute('href')), title, subtitle: dots(t((card.querySelector('[data-encore-id="cardSubtitle"]') || {}).textContent)), art: imgOf(card), href: a.getAttribute('href'), a, play: null });
        }
      }
      if (!items.length && /no results found/i.test(main.textContent || '')) return { state: 'empty', items: [] };
      // The top result is usually also the first song; keep it once.
      const seen = new Set();
      return { state: 'ready', items: items.filter((it) => !seen.has(it.href) && seen.add(it.href)) };
    },
    // Songs and episodes: the site's own play button. Everything else: the site's own link.
    // A song or episode row of a search, album or playlist page (role=row with its own track
    // link), for Duetport's own add button.
    rowAt(el) {
      const row = el && el.closest && el.closest('main [role="row"]');
      const a = row && row.querySelector('a[href^="/track/"], a[href^="/episode/"]');
      const title = a && t(a.textContent);
      if (!title) return null;
      const artist = Array.from(row.querySelectorAll('a[href^="/artist/"], a[href^="/show/"]')).map((x) => t(x.textContent)).filter(Boolean).join(', ');
      // Album pages draw no artwork per row; the album's cover is the page header's image.
      const head = /^\/album\//.test(location.pathname) && document.querySelector('main [data-testid="entity-header"]');
      return { row, link: a.getAttribute('href'), title, artist, art: imgOf(row) || (head ? imgOf(head) : null) };
    },
    // The album or playlist page on screen. Only some of its rows are drawn at a time; each says
    // its place in the list, and the list says how long it is (counting its heading).
    listPage() {
      if (!/^\/(album|playlist)\/|^\/collection\/tracks/.test(location.pathname)) return null;
      const main = document.querySelector('main');
      const grid = main && main.querySelector('[role="grid"][aria-rowcount]');
      if (!grid) return null;
      const n = Number(grid.getAttribute('aria-rowcount')) - 1;
      const at = (row) => { const e = row.closest('[aria-rowindex]') || row.querySelector('[aria-rowindex]'); return e ? Number(e.getAttribute('aria-rowindex')) : null; };
      return { title: t((main.querySelector('[data-testid="entity-header"] h1') || main.querySelector('h1') || {}).textContent), total: n > 0 ? n : null, at, rows: () => grid.querySelectorAll('[role="row"]') };
    },
    open(it) {
      if ((it.kind === 'song' || it.kind === 'episode') && it.play && it.play.isConnected) { it.play.click(); return; }
      if (it.a && it.a.isConnected) { it.a.click(); return; }
      if (it.href && TRACK.test(it.href)) { this.play(it.href); return; }
      if (it.href && ENTITY.test(it.href)) go(it.href);
    },
  };
  return self;
})()
