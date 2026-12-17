// YouTube Music specifics. The probes only read the page; search() types into the site's own
// search box and open() clicks the site's own link for a result, exactly as a user would.
(function () {
  const t = (s) => (s || '').replace(/\s+/g, ' ').trim();
  // Result rows say what they are first: "Song • Artist • 3:12" (seen 2026-12-16).
  const KINDS = { song: 'song', video: 'video', album: 'album', single: 'album', ep: 'album', artist: 'artist', playlist: 'playlist', episode: 'episode', podcast: 'podcast', profile: 'profile' };
  const LINK = /^(watch|browse|channel|playlist|podcast)\b/;
  const kindOfHref = (h) => /^watch/.test(h) ? 'song' : /^browse\/MPRE/.test(h) ? 'album' : /^channel/.test(h) ? 'artist' : /^playlist/.test(h) ? 'playlist' : /^podcast/.test(h) ? 'episode' : 'other';
  const linkOf = (el) => Array.from(el.querySelectorAll('a[href]')).find((a) => LINK.test(a.getAttribute('href') || '')) || null;
  // Row images load lazily; the element's own data has every size.
  const artOf = (el) => {
    try {
      const d = el.data || (el.__data && el.__data.data);
      const th = d && d.thumbnail && d.thumbnail.musicThumbnailRenderer && d.thumbnail.musicThumbnailRenderer.thumbnail.thumbnails;
      if (th && th.length) return th.reduce((a, b) => (Math.abs(b.width - 120) < Math.abs(a.width - 120) ? b : a)).url;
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

  return {
    // The player gets the `ad-showing` class while an ad plays (seen 2026-12-16).
    adHint() {
      return !!document.querySelector('.ad-showing, .ytp-ad-player-overlay, .ytp-ad-simple-ad-badge, .ytp-ad-preview-container');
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
        if (title) items.push(item(card.querySelector('.main-card-container') || card, title, sub, card));
      }
      for (const r of page.querySelectorAll('ytmusic-responsive-list-item-renderer')) {
        if (r.closest('ytmusic-card-shelf-renderer')) continue;
        const title = t((r.querySelector('.title') || {}).innerText);
        const sub = Array.from(r.querySelectorAll('.secondary-flex-columns yt-formatted-string')).map((c) => t(c.innerText)).filter(Boolean).join(' • ');
        if (title) items.push(item(r, title, sub));
        if (items.length >= 16) break;
      }
      if (!items.length) {
        const msg = page.querySelector('ytmusic-message-renderer');
        if (msg && /no results/i.test(msg.innerText || '')) return { state: 'empty', items: [] };
      }
      return { state: 'ready', items };
    },
    // The site's own link: songs and videos start playing, the rest open their page.
    open(it) {
      if (it.a && it.a.isConnected) { it.a.click(); return; }
      if (it.href) location.assign(new URL(it.href, location.origin + '/').href);
    },
  };
})()
