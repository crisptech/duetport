// YouTube Music specifics. Read-only probes; nothing here changes the page.
({
  // The player gets the `ad-showing` class while an ad plays (seen 2026-12-16).
  adHint() {
    return !!document.querySelector('.ad-showing, .ytp-ad-player-overlay, .ytp-ad-simple-ad-badge, .ytp-ad-preview-container');
  },
  signedIn() {
    if (document.querySelector('a.sign-in-link, a[href*="ServiceLogin"]')) return false;
    if (document.querySelector('ytmusic-settings-button img, ytmusic-settings-button yt-img-shadow')) return true;
    return null;
  },
})
