// Spotify specifics. Read-only probes; nothing here changes the page. Ads are also recognised
// from their metadata ("Advertisement", no artist) on the Rust side.
({
  adHint() {
    return !!document.querySelector('[data-testid="context-item-info-ad-title"], [data-testid="ad-link"], [data-testid="advertisement"]');
  },
  signedIn() {
    if (document.querySelector('[data-testid="login-button"]')) return false;
    if (document.querySelector('[data-testid="user-widget-link"]')) return true;
    return null;
  },
})
