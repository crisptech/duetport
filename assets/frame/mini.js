// Duetport mini player. Same state as the frame; drag anywhere that is not a button.
(function () {
  'use strict';
  const $ = (id) => document.getElementById(id);
  const post = (o) => { try { window.ipc.postMessage(JSON.stringify(o)); } catch (_) { /* not ready */ } };
  let S = null;
  let posAt = 0;
  Services.stamp();

  function render() {
    const np = S && S.nowPlaying;
    const art = $('art');
    const setImg = (img, src) => { if (src) { if (img.getAttribute('src') !== src) img.src = src; img.hidden = false; } else img.hidden = true; };
    if (np) document.body.dataset.svc = np.svc; else delete document.body.dataset.svc;
    $('skip-ad').hidden = !(np && np.canSkipAd);
    Services.skipRoom($('skip-ad'), np, 'mini', post);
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
    Services.renderHearts($('hearts'), S);
    // With a mix being filled the + adds there, and the list of mixes is not needed.
    const adding = S && S.mixes && S.mixes.adding;
    $('q-add').hidden = !(np && np.canQueue);
    $('mix-add').hidden = $('q-add').hidden || !!adding;
    $('q-add').title = 'Add this song to ' + (adding ? '"' + adding.name + '"' : 'the queue');
    $('q-add').setAttribute('aria-label', $('q-add').title);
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

  Services.wireHearts($('hearts'), post);
  $('q-add').addEventListener('click', () => {
    post({ cmd: 'queueAddPlaying' });
    const b = $('q-add');
    b.classList.remove('flash'); void b.offsetWidth; b.classList.add('flash');
  });
  $('mix-add').addEventListener('click', () => post({ cmd: 'mixPick', open: true }));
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
