# Changelog

All notable changes to Duetport are listed here. Versions follow [Semantic Versioning](https://semver.org/).

## Unreleased

- Search both services at once: one search box (sidebar or Ctrl+K) shows YouTube Music's and Spotify's own results side by side. Picking a song plays it in its service; albums, artists and playlists open there. Playback keeps going while you search.

## 0.1.0 - 2026-12-16

First release: the shell.

- YouTube Music and Spotify's web player in one window, switched from a sidebar. Both stay loaded and signed in; the hidden one keeps playing.
- One now-playing bar for whichever service is playing, with artwork, progress, play/pause, next and previous.
- Starting playback in one service pauses the other.
- One Windows media-controls entry and media-key support that follow the playing service.
- Mute either service from the bar without touching the other.
- Optional "Mute ads" setting (off by default): mutes a service while it plays an ad. Ads are never blocked or skipped.
- Tray icon with play/pause, next, previous, mini player and quit; optional "close button hides to tray".
- Always-on-top mini player.
- Light restyle of each service's page, with an off switch.
- Daily update check against GitHub releases (only tells you; can be turned off).
- Per-user installer; sign-ins and settings stay in `%LOCALAPPDATA%\Duetport` and survive uninstalling.
- `--selftest` runs the built-in checks against local stand-in pages; `--fixture` opens those pages; `--profile` picks another data folder.

Measured on Windows 11, WebView2 159: both services' pages running 0.72 s after launch (median of 5 runs); 823 MB private memory for both sites vs 913 MB in Edge with the same two sites (about 10% less, median of 3, 30 s after launch); installer 1.7 MB, 1.5 MB installed; 52 unit tests and 33 built-in self-test checks pass.
