# Changelog

All notable changes to Duetport are listed here. Versions follow [Semantic Versioning](https://semver.org/).

## Unreleased

## 0.4.1 - 2026-12-18

Liking a song on Spotify from the list works again.

- Fixed: the green heart's list often said "No songs found on Spotify" for songs Spotify has. Spotify now shows a song's like button only while the pointer is over its row, and Duetport waited for buttons that never appeared. Duetport now has each row draw its button (nothing is pressed) and waits up to 2.5 s for them. On the real site, 27 of 27 song rows for a search showed their like button (0 before); in the built-in checks the list shows 3 of 3 matches in 2.2 s (0 before) and a picked match is liked in 1.2 s.

## 0.4.0 - 2026-12-17

Like songs in either service from the player.

- Like songs from the player dock and the mini player: a red heart for YouTube Music and a green one for Spotify. The heart of the service that is playing likes the song there with the site's own like button. The other heart searches the other service for the song (without "Official Video", "ft. ..." and the like) and lists its top 5 song matches, already-liked ones marked; you pick one and it is added to your liked songs there, or edit the search words. A filled heart means the song is liked in that service. Nothing is liked without your pick, and Duetport never removes a like. Tried on the real sites: YouTube Music showed the like 0.17 s after the press, Spotify listed 5 matches in 2.0 s and showed the picked like 0.25 s after the press, and both likes were still there after a reload.
- The player dock is evenly spaced: 12 px between the dock and the window edges, the page above it, the artwork and the play button on every side (the play button was 4 px from the dock's edge). The play button is a little smaller (42 px, was 46).

## 0.3.0 - 2026-12-17

A new look, a Home page and Skip ad.

- New look: YouTube Music is red and white and Spotify is green and black throughout, each shown as a small record that spins while it plays. The app icon is a red and a green disc that overlap in yellow. The player became a floating dock with more room (96 px instead of 72, bigger artwork, a soft glow from the artwork) tinted in the playing service's color. The mini player and settings match.
- Home: Duetport now opens on Home, with one card per service (what it is playing and its own play button), Jump back in (songs you played lately in either service; one click plays them again and Home stays up), Your listening (time this week or all time, split by service, top 5 artists and songs) and picks read from each service's own home page.
- Search lives at the top of Home (Ctrl+K as before) and was reworked: both result lists scroll as one page with a single slim scrollbar instead of one per list, the first result of each service is shown larger, chips filter by songs, albums, artists, playlists or podcasts, and the arrow keys move through results. Home fills the space when the box is empty.
- Skip ad: when a YouTube Music ad shows its own Skip button, the dock and the mini player show Skip ad, so you notice it while looking at Spotify or Home. Clicking it tries YouTube's Skip button; YouTube ignores presses that do not come from you (3 of 3 real ads), so Duetport then brings up the YouTube Music page with the ad (1.25 s after the click) for you to press Skip there, and returns you to where you were when the ad ends. Duetport never skips or blocks an ad by itself, and the button only shows when YouTube offers Skip.
- Volume for each service: hover over a service's speaker in the dock for its own volume slider (the mouse wheel works too); clicking the speaker still mutes. Duetport's level scales the site's own volume, so the site's slider keeps working, and each level is remembered. Turning up a muted service unmutes it.
- Listening history (on by default) feeds Jump back in and Your listening. It is kept only on this PC in `history.json` (at most 5000 plays), never sent anywhere, and can be turned off or cleared in Settings.
- Jump within a song: the dock's progress bar can be dragged (or moved with the arrow keys) for YouTube Music. Spotify's web player does not take jumps from outside, so its bar only shows progress.
- When a service's page can't be reached, Duetport says "Couldn't load YouTube Music. Check your connection." with a Try again button (in the main area and on Home) instead of showing "Loading" forever; the dock stops showing the song from the page that is gone.
- Easier to use: the smallest window (720 x 460) now keeps the whole dock on screen (it was cut off by 38 px), with the sidebar showing icons only; fainter text is easier to read (contrast 5.0:1, was 3.6:1); the filter chips and This week / All time move with the arrow keys; song titles, artists and stats can be selected and copied from a small right-click menu; on a touch screen the first tap on a speaker opens its volume slider; under a minute of listening shows seconds ("5 s"), with a note on when a song counts as a play. The "Good evening" greeting is gone.
- Fixed: on a fresh start, playing a service from Home (without opening it first) could show "playing" while the song sat at 0:00, because the web engine holds back loading sound in a page that was never on screen. Duetport now lets the page load its player (the song moves 1 s per second from the first second; it stayed at 0:00 for 7 s and more before).

Measured on Windows 11, WebView2 159, against 0.2.0 (median of 3 interleaved runs on the built-in test pages): startup unchanged (window ready 504 ms vs 495 ms); idle on Home 0.07% CPU vs 1.5% and 221 MB private memory vs 276 MB, because Home keeps both service pages off screen (with a service on screen, expect 0.2.0's numbers). On the real sites, search from Home shows first results in 0.8 to 1.4 s, and both services' home picks arrive within 4 to 9 s of launch. Installer 1.86 MB (0.2.0: 1.80 MB). 88 unit tests and 74 built-in self-test checks pass.

## 0.2.0 - 2026-12-16

Search both services from one box.

- Search both services at once, as you type: one search box (sidebar or Ctrl+K) shows YouTube Music's and Spotify's own results side by side and keeps them updated while you type; no Enter needed. On the real sites, results for what is typed so far appear about 1 to 1.5 s after the first key, and the final list 1.1 to 1.5 s after the last. Explicit songs show the services' E mark. Picking a song plays it in its service; albums, artists and playlists open there. Playback keeps going while you search.
- Searches go to each service's own search page, the same as typing there. Duetport does not store or log what you search for (its log records only how many characters a query had).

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
