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
    box.classList.toggle('finding', !!f);
    box.querySelectorAll('.heart').forEach((b) => {
      const k = b.dataset.svc;
      const mine = b === own;
      const liked = mine ? np.liked === true : !!(L.saved && L.saved[k]);
      b.hidden = !mine && !S.services.includes(k);
      b.classList.toggle('liked', liked);
      b.classList.toggle('busy', !mine && !!f && f.svc === k && ['searching', 'saving'].includes(f.status));
      b.setAttribute('aria-pressed', liked ? 'true' : 'false');
      b.title = mine ? (liked ? 'In your liked songs on ' : 'Like on ') + label[k]
        : liked ? 'Liked on ' + label[k] + ' from here' : 'Find this song on ' + label[k] + ' and like it';
      b.setAttribute('aria-label', b.title);
    });
    more.hidden = !more.querySelector('.heart:not([hidden])');
  }

  window.Services = Object.freeze({ keys: LIST.map((s) => s.key), label, stamp, wireHearts, renderHearts });
})();
