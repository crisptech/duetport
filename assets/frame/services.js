// What the main window and the mini player share about the services: their names, the markup that
// exists once per service, and the heart.
(function () {
  'use strict';
  const LIST = [
    { key: 'ytm', name: 'YouTube Music', short: 'YT Music' },
    { key: 'spotify', name: 'Spotify', short: 'Spotify' },
    { key: 'soundcloud', name: 'SoundCloud', short: 'SoundCloud' },
  ];
  const label = Object.fromEntries(LIST.map((s) => [s.key, s.name]));

  // <template data-each> holds one service's piece: a copy for every service takes its place, with
  // {svc}, {name} and {short} filled in. They stay hidden until the state says which are on.
  function stamp() {
    document.querySelectorAll('template[data-each]').forEach((t) => {
      for (const s of LIST) {
        const c = t.content.cloneNode(true);
        const fill = (v) => v.replace(/\{(svc|name|short)\}/g, (_, k) => (k === 'svc' ? s.key : s[k]));
        const walk = document.createTreeWalker(c, NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_TEXT);
        for (let n = walk.nextNode(); n; n = walk.nextNode()) {
          if (n.nodeType === 3) { if (n.data.includes('{')) n.data = fill(n.data); continue; }
          for (const a of Array.from(n.attributes)) if (a.value.includes('{')) a.value = fill(a.value);
        }
        t.before(c);
      }
      t.remove();
    });
  }

  // One heart, in the playing service's colour: it presses that site's own like button. Pointing at
  // it (or reaching it with the keyboard, or a tap) slides out the other services' hearts beside
  // it; each lists that service's matches for the song, and the user picks which to like.
  function wireHearts(box, post) {
    const more = document.createElement('span');
    more.className = 'more';
    box.appendChild(more);
    let swallow = false;
    box.querySelectorAll('.heart').forEach((b) => {
      // Touch has no hover: the first tap shows the others, the next one likes.
      b.addEventListener('pointerdown', (e) => {
        if (e.pointerType === 'touch' && b.parentElement === box && more.childElementCount && !box.classList.contains('open')) { box.classList.add('open'); swallow = true; }
      });
      b.addEventListener('click', () => {
        if (swallow) { swallow = false; return; }
        box.classList.remove('open');
        post({ cmd: 'like', svc: b.dataset.svc });
      });
    });
    document.addEventListener('pointerdown', (e) => { if (!box.contains(e.target)) box.classList.remove('open'); });
  }
  function renderHearts(box, S) {
    const np = S && S.nowPlaying;
    const can = !!(np && np.title && !np.inAd);
    box.hidden = !can;
    if (!can) { box.classList.remove('open'); return; }
    const more = box.querySelector('.more');
    const own = box.querySelector('.heart[data-svc="' + np.svc + '"]');
    if (box.firstElementChild !== own || box.children.length > 2) {
      const had = document.activeElement;
      more.append(...Array.from(box.children).filter((e) => e !== more));
      box.prepend(own);
      // Always in the same order, whichever service plays.
      for (const s of LIST) { const h = more.querySelector('[data-svc="' + s.key + '"]'); if (h) more.append(h); }
      if (had && box.contains(had)) had.focus();
    }
    const L = S.likes || {};
    const f = L.finder;
    // The open list may be for another song (one of Home's): the dock's hearts stay in then.
    const mineToo = !!f && f.title === np.title && (f.artist || '') === (np.artist || '');
    box.classList.toggle('finding', mineToo);
    box.querySelectorAll('.heart').forEach((b) => {
      const k = b.dataset.svc;
      const mine = b === own;
      const liked = mine ? np.liked === true : !!(L.saved && L.saved[k]);
      b.hidden = !mine && !S.services.includes(k);
      b.classList.toggle('liked', liked);
      b.classList.toggle('busy', !mine && mineToo && f.svc === k && ['searching', 'saving'].includes(f.status));
      b.setAttribute('aria-pressed', liked ? 'true' : 'false');
      b.title = mine ? (liked ? 'In your liked songs on ' : 'Like on ') + label[k]
        : liked ? 'Liked on ' + label[k] + ' from here' : 'Find this song on ' + label[k] + ' and like it';
      b.setAttribute('aria-label', b.title);
    });
    more.hidden = !more.querySelector('.heart:not([hidden])');
  }

  // The service's own Skip button comes on top of ours (a page's view lies over this window): ours
  // takes its size and tells the app where it is.
  // With the site's page on screen its button only comes while the pointer is at ours: `coming` tells
  // the app the moment the pointer gets close, so the button is there before the press.
  let roomAt = '';
  let roomFor = null;
  let coming = null;
  let near = false;
  const CLOSE = 24;
  function skipRoom(b, np, place, post) {
    const r = np && np.canSkipAd && np.skipRoom && np.skipRoom.in === place ? np.skipRoom : null;
    b.classList.toggle('room', !!r);
    b.style.width = r ? r.w + 'px' : '';
    b.style.height = r ? r.h + 'px' : '';
    // The site's button looks the same and says the same, so the one can take the other's place unseen.
    const words = b.querySelector('span'), says = (r && r.label) || 'Skip ad';
    if (words.textContent !== says) words.textContent = says;
    roomFor = r ? () => {
      const q = b.getBoundingClientRect(), k = devicePixelRatio;
      const at = { x: Math.round(q.left * k), y: Math.round(q.top * k), w: Math.round(q.width * k), h: Math.round(q.height * k) };
      const s = JSON.stringify(at);
      if (s !== roomAt) { roomAt = s; post({ cmd: 'skipRoom', at }); }
    } : null;
    coming = r && r.reach ? (e) => {
      const q = b.getBoundingClientRect();
      const n = e.clientX > q.left - CLOSE && e.clientX < q.right + CLOSE && e.clientY > q.top - CLOSE && e.clientY < q.bottom + CLOSE;
      if (n && !near) post({ cmd: 'skipReach' });
      near = n;
    } : null;
    if (!coming) near = false;
    if (roomFor) { roomFor(); requestAnimationFrame(() => { if (roomFor) roomFor(); }); }
    else if (roomAt) { roomAt = ''; post({ cmd: 'skipRoom', at: null }); }
  }
  window.addEventListener('resize', () => { if (roomFor) roomFor(); });
  document.addEventListener('pointermove', (e) => { if (coming) coming(e); });
  document.documentElement.addEventListener('pointerleave', () => { near = false; });

  window.Services = Object.freeze({ skipRoom, keys: LIST.map((s) => s.key), label, stamp, wireHearts, renderHearts });
})();
