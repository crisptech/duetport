// Duetport test fixture: behaves like a music service for the adapter. Three short quiet tracks,
// Media Session metadata and handlers, and a fake ad shaped like each real service's ads
// (YouTube Music: `ad-showing` class and an advertiser as artist; Spotify: "Advertisement", no artist).
(function () {
  'use strict';
  const svc = new URLSearchParams(location.search).get('svc') === 'spotify' ? 'spotify' : 'ytm';
  const $ = (id) => document.getElementById(id);
  $('svc').textContent = svc === 'spotify' ? 'Spotify stand-in' : 'YouTube Music stand-in';
  document.title = 'Duetport test fixture (' + svc + ')';

  // Signed-in markers the adapters look for.
  const acc = svc === 'spotify' ? document.createElement('a') : document.createElement('ytmusic-settings-button');
  if (svc === 'spotify') acc.setAttribute('data-testid', 'user-widget-link');
  else acc.appendChild(document.createElement('img'));
  $('account').appendChild(acc);

  // A quiet sine tone as a WAV blob (8 kHz mono 16-bit), so WebView2 sees real audio.
  const wav = (seconds, freq, amp) => {
    const rate = 8000, n = Math.floor(seconds * rate);
    const buf = new ArrayBuffer(44 + n * 2), v = new DataView(buf);
    const str = (o, s) => { for (let i = 0; i < s.length; i++) v.setUint8(o + i, s.charCodeAt(i)); };
    str(0, 'RIFF'); v.setUint32(4, 36 + n * 2, true); str(8, 'WAVE'); str(12, 'fmt ');
    v.setUint32(16, 16, true); v.setUint16(20, 1, true); v.setUint16(22, 1, true);
    v.setUint32(24, rate, true); v.setUint32(28, rate * 2, true); v.setUint16(32, 2, true); v.setUint16(34, 16, true);
    str(36, 'data'); v.setUint32(40, n * 2, true);
    for (let i = 0; i < n; i++) v.setInt16(44 + i * 2, Math.round(Math.sin((2 * Math.PI * freq * i) / rate) * amp * 32767), true);
    return URL.createObjectURL(new Blob([buf], { type: 'audio/wav' }));
  };
  const tracks = [
    { title: 'Fixture One', freq: 330 }, { title: 'Fixture Two', freq: 392 }, { title: 'Fixture Three', freq: 440 },
  ].map((t, i) => Object.assign(t, {
    artist: 'Test tones (' + svc + ')', album: 'Duetport fixtures',
    src: wav(30, t.freq, 0.02), art: 'http://fixture.localhost/art-' + (i + 1) + '.svg',
  }));

  const audio = new Audio();
  audio.preload = 'auto';
  $('player').appendChild(audio);
  let i = 0;
  let inAd = false;
  let adTimer = 0;

  const setMeta = (m) => {
    navigator.mediaSession.metadata = new MediaMetadata({
      title: m.title, artist: m.artist, album: m.album || '',
      artwork: m.art ? [{ src: m.art, sizes: '300x300', type: 'image/svg+xml' }] : [],
    });
    $('title').textContent = m.title; $('artist').textContent = m.artist;
    $('art').src = m.art || 'art-ad.svg';
  };
  const load = (k, autoplay) => {
    i = (k + tracks.length) % tracks.length;
    const t = tracks[i];
    audio.src = t.src;
    setMeta(t);
    if (autoplay) audio.play();
  };
  const show = () => { $('state').textContent = audio.paused ? 'paused' : 'playing'; };
  audio.addEventListener('play', show);
  audio.addEventListener('pause', show);
  audio.addEventListener('ended', () => { if (!inAd) load(i + 1, true); });

  const ms = navigator.mediaSession;
  ms.setActionHandler('play', () => audio.play());
  ms.setActionHandler('pause', () => audio.pause());
  ms.setActionHandler('nexttrack', () => { if (!inAd) load(i + 1, true); });
  ms.setActionHandler('previoustrack', () => { if (!inAd) load(i - 1, true); });

  // Fake ad: pauses the song, plays an ad-shaped item for `seconds`, then resumes the song.
  const ad = (seconds) => {
    if (inAd) return;
    inAd = true;
    const resumeAt = audio.currentTime;
    const song = i;
    audio.src = wav(seconds, 660, 0.02);
    if (svc === 'spotify') {
      setMeta({ title: 'Advertisement', artist: '' });
      const hint = document.createElement('a');
      hint.setAttribute('data-testid', 'context-item-info-ad-title');
      hint.id = 'ad-hint';
      document.body.appendChild(hint);
    } else {
      setMeta({ title: 'Fixture sponsor', artist: 'Example Advertiser' });
      document.body.classList.add('ad-showing');
    }
    audio.play();
    clearTimeout(adTimer);
    adTimer = setTimeout(() => {
      inAd = false;
      document.body.classList.remove('ad-showing');
      const h = document.getElementById('ad-hint');
      if (h) h.remove();
      load(song, false);
      audio.currentTime = resumeAt;
      audio.play();
    }, seconds * 1000);
  };

  $('play').addEventListener('click', () => audio.play());
  $('pause').addEventListener('click', () => audio.pause());
  $('next').addEventListener('click', () => { if (!inAd) load(i + 1, true); });
  $('ad').addEventListener('click', () => ad(4));

  window.__fixture = Object.freeze({ ad, state: () => ({ i, inAd, paused: audio.paused, t: audio.currentTime }) });
  load(0, false);
})();
