// Duetport mini player. Same state as the frame; drag anywhere that is not a button.
(function () {
  'use strict';
  const $ = (id) => document.getElementById(id);
  const post = (o) => { try { window.ipc.postMessage(JSON.stringify(o)); } catch (_) { /* not ready */ } };
  let S = null;
  let posAt = 0;

  function render() {
    const np = S && S.nowPlaying;
    const art = $('art');
    const setImg = (img, src) => { if (src) { if (img.getAttribute('src') !== src) img.src = src; img.hidden = false; } else img.hidden = true; };
    if (np) document.body.dataset.svc = np.svc; else delete document.body.dataset.svc;
    $('skip-ad').hidden = !(np && np.canSkipAd);
    setImg($('bg'), np && np.artwork);
    if (np) {
      $('title').textContent = np.title || (np.inAd ? 'Advertisement' : np.label);
      $('sub').textContent = [np.inAd ? 'Ad' : np.artist, np.label].filter(Boolean).join(' · ');
      setImg(art, np.artwork);
      $('ico-play').toggleAttribute('hidden', !!np.playing); $('ico-pause').toggleAttribute('hidden', !np.playing);
      $('play').title = np.playing ? 'Pause' : 'Play';
      $('next').disabled = !np.canNext; $('prev').disabled = !np.canPrevious;
    } else {
      $('title').textContent = 'Nothing playing'; $('sub').textContent = 'Duetport';
      art.hidden = true; $('ico-play').toggleAttribute('hidden', false); $('ico-pause').toggleAttribute('hidden', true);
      $('next').disabled = true; $('prev').disabled = true;
    }
    // Hearts: the playing service's own like, or (the other one) the main window's like list.
    const can = !!(np && np.title && !np.inAd);
    $('hearts').hidden = !can;
    if (can) {
      const L = S.likes || {};
      document.querySelectorAll('.heart').forEach((b) => {
        const k = b.dataset.svc;
        const own = k === np.svc;
        const name = k === 'ytm' ? 'YouTube Music' : 'Spotify';
        const liked = own ? np.liked === true : !!(L.saved && L.saved[k]);
        b.classList.toggle('liked', liked);
        b.setAttribute('aria-pressed', liked ? 'true' : 'false');
        b.title = own ? (liked ? 'In your liked songs on ' : 'Like on ') + name : liked ? 'Liked on ' + name + ' from here' : 'Find this song on ' + name + ' and like it';
        b.setAttribute('aria-label', b.title);
      });
    }
    $('q-add').hidden = !(np && np.canQueue);
    posAt = performance.now();
    tick();
  }
  function tick() {
    const np = S && S.nowPlaying;
    if (!np || np.position == null || !np.duration) { $('fill').style.width = '0%'; return; }
    let p = np.position + (np.playing ? (performance.now() - posAt) / 1000 : 0);
    $('fill').style.width = Math.min(100, (p / np.duration) * 100) + '%';
  }
  setInterval(() => { if (S && S.nowPlaying && S.nowPlaying.playing) tick(); }, 500);

  document.querySelectorAll('.heart').forEach((b) => b.addEventListener('click', () => post({ cmd: 'like', svc: b.dataset.svc })));
  $('q-add').addEventListener('click', () => {
    post({ cmd: 'queueAddPlaying' });
    const b = $('q-add');
    b.classList.remove('flash'); void b.offsetWidth; b.classList.add('flash');
  });
  $('play').addEventListener('click', () => post({ cmd: 'toggle' }));
  $('skip-ad').addEventListener('click', () => post({ cmd: 'skipAd' }));
  $('next').addEventListener('click', () => post({ cmd: 'next' }));
  $('prev').addEventListener('click', () => post({ cmd: 'previous' }));
  $('expand').addEventListener('click', () => post({ cmd: 'expand' }));
  $('close').addEventListener('click', () => post({ cmd: 'mini', open: false }));
  document.addEventListener('mousedown', (e) => {
    if (e.button === 0 && !e.target.closest('button')) post({ cmd: 'drag' });
  });
  document.addEventListener('contextmenu', (e) => e.preventDefault());

  window.dp = Object.freeze({ update(state) { S = state; render(); } });
  post({ cmd: 'ready' });
})();
