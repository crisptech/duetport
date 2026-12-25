// YouTube Music specifics. The probes only read the page; search() types into the site's own
// search box and open() clicks the site's own link for a result, exactly as a user would.
(function () {
  const t = (s) => (s || '').replace(/\s+/g, ' ').trim();
  // Result rows say what they are first: "Song • Artist • 3:12" (seen 2026-12-16).
  const KINDS = { song: 'song', video: 'video', album: 'album', single: 'album', ep: 'album', artist: 'artist', playlist: 'playlist', episode: 'episode', podcast: 'podcast', profile: 'profile' };
  let fallback = 0;
  const LINK = /^(watch|browse|channel|playlist|podcast)\b/;
  const kindOfHref = (h) => /^watch/.test(h) ? 'song' : /^browse\/MPRE/.test(h) ? 'album' : /^channel/.test(h) ? 'artist' : /^playlist/.test(h) ? 'playlist' : /^podcast/.test(h) ? 'episode' : 'other';
  const linkOf = (el) => Array.from(el.querySelectorAll('a[href]')).find((a) => LINK.test(a.getAttribute('href') || '')) || null;
  // Row images load lazily; the element's own data has every size.
  // The item's own thumbnail list, nearest to `size` px: rows keep it in `thumbnail`, cards
  // (home shelves) in `thumbnailRenderer`. The <img> is a placeholder until scrolled into view,
  // which never happens while the page is hidden.
  const artOf = (el, size) => {
    const want = size || 120;
    try {
      const d = el.data || (el.__data && el.__data.data);
      const r = d && (d.thumbnail || d.thumbnailRenderer);
      const th = r && r.musicThumbnailRenderer && r.musicThumbnailRenderer.thumbnail.thumbnails;
      if (th && th.length) return th.reduce((a, b) => (Math.abs(b.width - want) < Math.abs(a.width - want) ? b : a)).url;
    } catch (_) { /* fall back to the image */ }
    const img = el.querySelector('img');
    return img && /^https?:/.test(img.src) ? img.src : null;
  };
  // dataEl: the element that carries the row's data (the top card keeps it on the card itself).
  const item = (el, title, sub, dataEl) => {
    const parts = sub.split(/\s*[•|]\s*/).filter(Boolean);
    const a = linkOf(el);
    const href = a ? a.getAttribute('href') : '';
    let kind = KINDS[(parts[0] || '').toLowerCase()];
    if (kind) parts.shift(); else kind = kindOfHref(href);
    // YouTube Music's "E" badge: an icon labelled Explicit in the row's (or card's) badges.
    const explicit = [el, dataEl].some((x) => x && !!x.querySelector('ytmusic-inline-badge-renderer [aria-label="Explicit" i], .explicit-badge'));
    return { kind, title, subtitle: parts.join(' · '), art: artOf(dataEl || el) || artOf(el), explicit, href, a };
  };

  // A like button and its state (seen 2026-12-17): song rows and the player bar each hold a
  // ytmusic-like-button-renderer with like-status LIKE / INDIFFERENT / DISLIKE; its first button
  // is Like. Video rows have none (their like is in the row's menu), so they are not offered.
  const likeIn = (root) => {
    const r = root && root.isConnected && root.querySelector('ytmusic-like-button-renderer');
    const b = r && r.querySelector('button');
    return b ? { button: b, liked: r.getAttribute('like-status') === 'LIKE' } : null;
  };
  const visible = (el) => !!el && el.isConnected && !el.disabled && el.getClientRects().length > 0 && getComputedStyle(el).visibility !== 'hidden';
  // Since 2026-12-20 a search's song rows have no like button (only episodes keep one): "Add to
  // liked songs" is an item of the row's Action menu, and the row's data says it has one. The
  // menu is opened, that item (never "Remove from liked songs") is pressed, and the menu closes
  // by itself; a song the menu shows as liked already is marked so, and the menu is closed.
  const menuLiked = new WeakMap();
  const hasMenuLike = (row) => !!row && row.isConnected && JSON.stringify((row.data && row.data.menu) || {}).includes('"likeEndpoint"');
  const dropdown = () => document.querySelector('ytmusic-popup-container tp-yt-iron-dropdown');
  const menuLike = (row) => {
    const b = row.querySelector('ytmusic-menu-renderer button');
    if (!b) return;
    b.click();
    const until = Date.now() + 2000;
    const look = () => {
      const pop = dropdown();
      const item = pop && pop.opened && Array.from(pop.querySelectorAll('ytmusic-toggle-menu-service-item-renderer')).find((x) => /liked songs/i.test(x.innerText || ''));
      if (!item) { if (Date.now() < until) setTimeout(look, 100); else if (pop && pop.close) pop.close(); return; }
      const text = (item.innerText || '').trim();
      if (/^add to liked songs$/i.test(text)) { item.click(); menuLiked.set(row, true); return; }
      if (/^remove from liked songs$/i.test(text)) menuLiked.set(row, true);
      if (pop.close) pop.close();
    };
    setTimeout(look, 100);
  };
  const VIDEO_ID = /^[A-Za-z0-9_-]{6,40}$/;

  return {
    // The player gets the `ad-showing` class while an ad plays (seen 2026-12-16).
    adHint() {
      return !!document.querySelector('.ad-showing, .ytp-ad-player-overlay, .ytp-ad-simple-ad-badge, .ytp-ad-preview-container');
    },
    // YouTube's own Skip button, only once YouTube shows it (after its countdown).
    adSkip() {
      return Array.from(document.querySelectorAll('.ytp-skip-ad-button, .ytp-ad-skip-button-modern, .ytp-ad-skip-button, .ytp-ad-skip-button-slot button')).find(visible) || null;
    },
    // The playing video's id from the player itself, else from the address.
    link() {
      let id = '';
      try { const p = document.getElementById('movie_player'); id = (p && p.getVideoData && p.getVideoData().video_id) || ''; } catch (_) { id = ''; }
      if (!id && location.pathname === '/watch') id = new URLSearchParams(location.search).get('v') || '';
      return VIDEO_ID.test(id) ? 'watch?v=' + id : null;
    },
    // The player page's tabs are Up next, Lyrics, Related (seen 2026-12-19): the second is off for
    // a song without lyrics, while the last song's words stay in the page. Pressing it changes
    // neither the address nor what is on screen while the player page is closed.
    lyrics: {
      tabs() { return document.querySelectorAll('ytmusic-player-page tp-yt-paper-tab'); },
      state() {
        const T = this.tabs();
        if (T.length < 3) return null;
        if (T[1].getAttribute('aria-disabled') === 'true') return 'off';
        return this.isOpen() ? 'open' : 'closed';
      },
      isOpen() { const T = this.tabs(); return T.length > 2 && T[1].getAttribute('aria-selected') === 'true'; },
      press(on) {
        const T = this.tabs();
        if (on) {
          this.was = Math.max(0, Array.from(T).findIndex((x) => x.getAttribute('aria-selected') === 'true'));
          T[1].click();
        } else (T[this.was] && T[this.was].getAttribute('aria-disabled') !== 'true' ? T[this.was] : T[0]).click();
      },
      read() {
        const shelf = document.querySelector('ytmusic-tab-renderer[page-type="MUSIC_PAGE_TYPE_TRACK_LYRICS"] ytmusic-description-shelf-renderer');
        const words = ((shelf && shelf.querySelector('.description')) || {}).textContent || '';
        return {
          lines: words.trim() ? words.trim().split(/\r?\n/).map((x) => ({ text: t(x) })) : [],
          credit: t(((shelf && shelf.querySelector('.footer')) || {}).textContent),
        };
      },
    },
    likeNow() {
      const old = likeIn(document.querySelector('ytmusic-player-bar'));
      if (old) return old;
      // Since 2026-12 the player is ytmusic-miniplayer and its like is YouTube's own toggle
      // (aria-pressed), in two copies: the one on screen, else the other.
      const bs = [...document.querySelectorAll('ytmusic-miniplayer like-button-view-model button[aria-pressed]')];
      const b = bs.find(visible) || bs[0];
      return b ? { button: b, liked: b.getAttribute('aria-pressed') === 'true' } : null;
    },
    // The row may have been redrawn since it was listed: find it again by its link.
    likeOf(it) {
      if ((!it.row || !it.row.isConnected) && it.href) {
        const a = document.querySelector('ytmusic-search-page a[href="' + CSS.escape(it.href) + '"]');
        it.row = a && a.closest('ytmusic-responsive-list-item-renderer');
      }
      const own = likeIn(it.row);
      if (own || !hasMenuLike(it.row)) return own;
      const row = it.row;
      return { button: { click() { menuLike(row); } }, liked: menuLiked.get(row) === true };
    },
    // The site's own in-page navigation to the song (seen 2026-12-18: playing 0.24-0.51 s later,
    // no reload). If the address does not follow, the watch address is loaded instead (1.5 s,
    // reloads the page); it starts playing by itself. Not once the page has gone anywhere else:
    // that is a newer song, or a search.
    play(link) {
      const m = /^watch\?v=([A-Za-z0-9_-]{6,40})$/.exec(link);
      if (!m) return;
      const load = () => location.assign(new URL(link, location.origin + '/').href);
      const app = document.querySelector('ytmusic-app');
      clearTimeout(fallback);
      if (!app) { load(); return; }
      const was = location.href;
      app.dispatchEvent(new CustomEvent('yt-navigate', { bubbles: true, composed: true, detail: { endpoint: { watchEndpoint: { videoId: m[1] } } } }));
      fallback = setTimeout(() => { if (location.href === was && new URLSearchParams(location.search).get('v') !== m[1]) load(); }, 1500);
    },
    // Home's shelves: quick picks rows and carousel cards, in the page's order.
    picks() {
      if (location.pathname !== '/') return [];
      const out = [];
      for (const shelf of document.querySelectorAll('ytmusic-carousel-shelf-renderer, ytmusic-grid-renderer')) {
        for (const el of shelf.querySelectorAll('ytmusic-two-row-item-renderer, ytmusic-responsive-list-item-renderer')) {
          const two = el.tagName.toLowerCase() === 'ytmusic-two-row-item-renderer';
          const title = t((el.querySelector('.title') || {}).innerText);
          const sub = two ? t((el.querySelector('.subtitle') || {}).innerText)
            : Array.from(el.querySelectorAll('.secondary-flex-columns yt-formatted-string')).map((c) => t(c.innerText)).filter(Boolean).join(' • ');
          if (!title) continue;
          const it = item(el, title, sub);
          if (!it.a) continue;
          it.art = artOf(el, 226) || it.art;
          out.push(it);
          if (out.length >= 12) return out;
        }
      }
      return out;
    },
    signedIn() {
      if (document.querySelector('a.sign-in-link, a[href*="ServiceLogin"]')) return false;
      if (document.querySelector('ytmusic-settings-button img, ytmusic-settings-button yt-img-shadow')) return true;
      return null;
    },
    // The box submits on a keypress Enter; a plain history change is ignored by the app.
    search(q) {
      const input = document.querySelector('ytmusic-search-box input');
      if (!input) throw new Error('no search box');
      input.focus();
      input.value = q;
      input.dispatchEvent(new Event('input', { bubbles: true }));
      for (const type of ['keydown', 'keypress', 'keyup']) {
        input.dispatchEvent(new KeyboardEvent(type, { key: 'Enter', code: 'Enter', charCode: type === 'keypress' ? 13 : 0, bubbles: true, composed: true }));
      }
      input.blur();
    },
    collect(q) {
      const page = document.querySelector('ytmusic-search-page');
      if (!page || page.hidden) return { state: 'loading', items: [] };
      if (q !== null && new URLSearchParams(location.search).get('q') !== q) return { state: 'loading', items: [] };
      const items = [];
      const card = page.querySelector('ytmusic-card-shelf-renderer');
      if (card) {
        const title = t((card.querySelector('.card-content-container h2, .main-card-title, yt-formatted-string.title') || {}).innerText);
        const sub = t((card.querySelector('.subtitle') || {}).innerText);
        if (title) items.push(Object.assign(item(card.querySelector('.main-card-container') || card, title, sub, card), { row: card }));
      }
      for (const r of page.querySelectorAll('ytmusic-responsive-list-item-renderer')) {
        if (r.closest('ytmusic-card-shelf-renderer')) continue;
        const title = t((r.querySelector('.title') || {}).innerText);
        const sub = Array.from(r.querySelectorAll('.secondary-flex-columns yt-formatted-string')).map((c) => t(c.innerText)).filter(Boolean).join(' • ');
        if (title) items.push(Object.assign(item(r, title, sub), { row: r }));
        if (items.length >= 16) break;
      }
      if (!items.length) {
        const msg = page.querySelector('ytmusic-message-renderer');
        if (msg && /no results/i.test(msg.innerText || '')) return { state: 'empty', items: [] };
      }
      return { state: 'ready', items };
    },
    // A song or video row of a search, album or playlist page, for Duetport's own add button.
    rowAt(el) {
      const row = el && el.closest && el.closest('ytmusic-responsive-list-item-renderer');
      if (!row) return null;
      // A song filed as a podcast episode (seen in charts, 2026-12-23) links podcast/<video id>.
      const hrefs = Array.from(row.querySelectorAll('a[href]')).map((x) => x.getAttribute('href') || '');
      const ep = hrefs.map((h) => /^podcast\/([\w-]{11})$/.exec(h)).find(Boolean);
      const link = hrefs.find((h) => /^watch\?v=/.test(h)) || (ep ? 'watch?v=' + ep[1] : null);
      const title = t((row.querySelector('.title') || {}).innerText);
      if (!link || !title) return null;
      const sub = Array.from(row.querySelectorAll('.secondary-flex-columns yt-formatted-string')).map((c) => t(c.innerText)).filter(Boolean).join(' • ');
      const it = item(row, title, sub);
      if (it.kind !== 'song' && it.kind !== 'video' && !ep) return null;
      // Album pages draw no artwork per row; the album's own cover is in the page header's data.
      const head = !it.art && Array.from(document.querySelectorAll('ytmusic-responsive-header-renderer')).find((h) => h.getBoundingClientRect().height);
      return { row, link, title, artist: it.subtitle.split(' · ')[0] || '', art: it.art || (head ? artOf(head) : null) };
    },
    // The album or playlist page on screen: its name, how many songs it says it has, and its own
    // rows (not the suggestions below them). Pages left earlier stay in the DOM, undrawn.
    listPage() {
      if (!/^\/(playlist|browse\/)/.test(location.pathname)) return null;
      const drawn = (e) => e.getBoundingClientRect().height > 0;
      const head = Array.from(document.querySelectorAll('ytmusic-responsive-header-renderer')).find(drawn);
      const shelf = head && Array.from(document.querySelectorAll('ytmusic-playlist-shelf-renderer, ytmusic-shelf-renderer')).find(drawn);
      if (!shelf) return null;
      const n = /([\d,.]+)\s+(?:songs?|tracks?|videos?)\b/i.exec(head.innerText || '');
      return { title: t((head.querySelector('h1, .title') || {}).innerText), total: n ? Number(n[1].replace(/\D/g, '')) : null, rows: () => shelf.querySelectorAll('ytmusic-responsive-list-item-renderer') };
    },
    // The site's own link: songs and videos start playing, the rest open their page.
    open(it) {
      if (it.a && it.a.isConnected) { it.a.click(); return; }
      if (it.href) location.assign(new URL(it.href, location.origin + '/').href);
    },
  };
})()
