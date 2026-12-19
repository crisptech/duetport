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
  const go = (path) => {
    history.pushState({}, '', path);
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
  let playTimer = 0;
  let playSeq = 0;

  return {
    adHint() {
      return !!document.querySelector('[data-testid="context-item-info-ad-title"], [data-testid="ad-link"], [data-testid="advertisement"]');
    },
    // Spotify offers no Skip button on free-tier ads, so there is never one to press.
    adSkip() { return null; },
    // The playing track from the now-playing bar: its own track link, or the album link that
    // highlights it (`/album/..?highlight=spotify:track:<id>`).
    link() {
      const bar = document.querySelector('[data-testid="now-playing-widget"]') || document.querySelector('footer') || document;
      for (const a of bar.querySelectorAll('a[href]')) {
        const href = a.getAttribute('href') || '';
        const path = href.split('?')[0];
        if (TRACK.test(path)) return path;
        const m = /[?&]highlight=spotify:(track|episode):([A-Za-z0-9]{6,40})/.exec(href);
        if (m) return '/' + m[1] + '/' + m[2];
      }
      return null;
    },
    likeNow() {
      return likeIn(document.querySelector('[data-testid="now-playing-widget"]'));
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
    play(link) {
      if (!TRACK.test(link)) return;
      const sel = 'main [data-testid="action-bar-row"] [data-testid="play-button"]';
      const moved = location.pathname !== link;
      const old = moved ? document.querySelector(sel) : null;
      const me = ++playSeq;
      if (moved) go(link);
      clearInterval(playTimer);
      const t0 = Date.now();
      playTimer = setInterval(() => {
        const b = location.pathname === link && document.querySelector(sel);
        if (b && (b !== old || Date.now() - t0 > 1200)) {
          clearInterval(playTimer);
          b.click();
          if (moved) setTimeout(() => { if (playSeq === me && location.pathname === link) history.back(); }, 1500);
        } else if (Date.now() - t0 > 10000) clearInterval(playTimer);
      }, 250);
    },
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
    search(q) {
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
    open(it) {
      if ((it.kind === 'song' || it.kind === 'episode') && it.play && it.play.isConnected) { it.play.click(); return; }
      if (it.a && it.a.isConnected) { it.a.click(); return; }
      if (it.href && TRACK.test(it.href)) { this.play(it.href); return; }
      if (it.href && ENTITY.test(it.href)) go(it.href);
    },
  };
})()
