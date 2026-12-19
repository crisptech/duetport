# Duetport

<img src="assets/icon-256.png" alt="" width="72" align="right">

Your YouTube Music and Spotify accounts in one Windows window.

Duetport shows each service's own web player, one at a time, inside a single app with a shared
sidebar, a Home page that searches both and remembers what you play, one queue that mixes songs
from both, the playing song's lyrics, one player dock, one entry in Windows media controls, a tray icon and a small
always-on-top player. You sign in with your own accounts. Nothing is downloaded, unlocked or
copied: playback, ads and account limits are exactly what the services' own websites give you.

> **Unofficial.** Duetport is an independent open-source project by Crisp Tech. It is not
> affiliated with, endorsed by or sponsored by Spotify AB, Google LLC or YouTube. "Spotify",
> "YouTube" and "YouTube Music" are trademarks of their owners and are used here only to say
> which websites the app can open.

![Duetport's Home: both services side by side, recently played, listening stats and picks from each service's home (shown with the built-in test pages)](docs/screenshots/home.png)

![Searching both services at once (shown with the built-in test pages)](docs/screenshots/search.png)

![The Spotify view while YouTube Music plays a skippable ad: Skip ad in the dock (shown with the built-in test pages)](docs/screenshots/main.png)

![The queue beside Spotify's page: songs from both services, playing one after another (shown with the built-in test pages)](docs/screenshots/queue.png)

![Liking a YouTube Music song on Spotify: the green heart lists Spotify's top matches to pick from (shown with the built-in test pages)](docs/screenshots/likes.png)

![The lyrics beside Spotify's page, with the line being sung lit (shown with the built-in test pages and made-up lyrics)](docs/screenshots/lyrics.png)

<img src="docs/screenshots/mini.png" alt="The mini player, with a heart for each service" width="416">

## Features

- **Both services, one window.** Switch between YouTube Music and Spotify from the sidebar. Both
  stay loaded and signed in, so switching is instant and the hidden one keeps playing.
- **Home.** Duetport opens on Home: one card per service with what it is playing (and its own
  play button), **Jump back in** with the songs you played lately in either service, **Your
  listening** (time this week or all time, split by service, top artists and songs) and picks from
  each service's own home page.
- **Search both at once, as you type.** The search box at the top of Home (Ctrl+K) runs what you
  have typed so far in each service's own search and shows both result lists side by side in one
  scrolling page, updating as you type. Filter by songs, albums, artists, playlists or podcasts,
  and move through results with the arrow keys. Explicit songs carry the services' own E mark.
  Pick a song to play it, or an album, artist or playlist to open it, in its own service.
  Playback keeps going while you search.
- **One player dock** with artwork, title, artist, progress and play/pause, next and previous
  for whichever service is playing, tinted in that service's color. Drag the progress bar (or use
  the arrow keys on it) to jump within a YouTube Music song. Spotify's web player does not take
  jumps from outside, so its bar only shows progress.
- **Like songs from the dock, in either service.** Next to the song are two hearts: red for
  YouTube Music, green for Spotify. The heart of the service that is playing likes the song there
  (the site's own like button). The other heart looks the song up in the other service and lists
  its top 5 song matches; you pick which one to like (or change the search words), so a song
  you hear on YouTube Music can land in your Spotify Liked Songs, and the other way round. A heart
  is filled when the song is liked there. Duetport never likes anything you did not pick and never
  removes a like; to unlike, use the service itself. The mini player has the hearts too.
- **One queue for both services.** Queue songs from YouTube Music and Spotify in any mix and
  they play one after another, each in its own service: near the end of a song Duetport pauses
  it (about 0.1 s early, so the service does not start a song of its own) and starts the next one
  in whichever service it is from. The window stays where you are; only the dock changes. Add
  songs with the **+** next to a search result (or Shift+Enter on it), the **+** in the dock or
  the mini player for the song playing, or Duetport's **+** that appears on a song row when you
  point at it inside YouTube Music or Spotify (search, album and playlist pages). The queue panel
  opens from the dock: drag (or Alt+Up/Down) to reorder, remove, shuffle, clear, or click a song
  to play it now. A song you start yourself plays at once and the queue carries on after it.
  **Next** goes to the queue while songs wait. When the queue runs out, the service playing
  carries on with its own picks. Ads are never cut: a queued song waits until an ad is over. The
  queue (up to 200 songs) is kept when you quit.
- **Lyrics of the song playing**, beside the page, from the service that plays it. For Spotify
  songs the line being sung lights up and stays in view; scroll yourself and it stops following
  until you press **Follow the song**, and clicking a line jumps there. YouTube Music gives its
  lyrics as plain text without times, so there you scroll by hand. The panel moves on with the
  song, also when the queue goes from one service to the other. It says so when the service has
  no lyrics for a song (common for videos on YouTube Music) or wants you to sign in first
  (Spotify). Duetport looks nowhere else for lyrics.
- **Sleep timer.** The moon in the dock pauses playback in 15, 30, 45 or 60 minutes, or at the
  end of the song playing.
- **Song pop-ups (optional, off by default).** When the song changes while Duetport is minimised,
  in the tray or behind other windows, Windows shows a small silent notice with the song, its
  artist and artwork. Click it to bring Duetport back. Never for ads.
- **Says when a service can't load.** If a service's page can't be reached (offline, blocked),
  Duetport says so with a **Try again** button instead of showing a blank page or "Loading".
- **Skip ad, only when YouTube offers it.** When a YouTube Music ad shows its own Skip button, the
  dock (and the mini player) shows **Skip ad**, so you notice it from any view. Clicking it tries
  YouTube's Skip button; YouTube currently ignores presses that do not come from you, so Duetport
  then brings up the YouTube Music page with the ad and you press Skip there. When the ad is over
  you are back where you were. Duetport never skips or blocks an ad by itself. Spotify's free tier
  has no skippable ads, so the button never shows there.
- **One at a time.** Starting playback in one service pauses the other.
- **Media keys and Windows media controls.** One entry, named Duetport, follows whichever service
  is playing. Keyboard media keys and the taskbar's media flyout control it.
- **Per-service mute and volume** from the dock, without touching the other service. Click a
  service's speaker to mute it; hover over it (or use the mouse wheel) for its own volume
  slider. Each level is remembered and works on top of the site's own volume. On a touch
  screen, the first tap on a speaker opens its slider and a second tap mutes.
- **Mute ads (optional, off by default).** Mutes a service while it plays an ad. The ad still
  plays; nothing is blocked. This may be against the services' terms; it is your call.
- **Listening history (on by default)** for Jump back in and Your listening, kept only on this
  PC. Turn it off or clear it in Settings.
- **Tray icon** with play/pause, next, previous, mini player and quit. Optionally keep playing when
  the window is closed.
- **Mini player** that stays on top of other windows (can be turned off).
- **Light restyle** of each service's page (thin scrollbars, rounded artwork, clearer focus
  rings), with a switch to turn it off.
- **Its own look.** YouTube Music is red and white and Spotify is green and black everywhere in
  the app, each shown as a small record that spins while it plays.
- **Keyboard friendly.** Duetport's own controls work from the keyboard with a visible focus
  ring, option groups move with the arrow keys, and song titles, artists and stats can be
  selected and copied (right-click for Copy).
- **Update check** once a day against this project's GitHub releases. It only tells you; nothing
  is downloaded or installed by itself. Can be turned off.

## Install

Download `duetport_<version>_x64-setup.exe` from the
[releases page](https://github.com/crisptech/duetport/releases) and run it. It installs for your
user only (no admin rights) into `%LOCALAPPDATA%\Duetport` and adds a Start menu entry. If Microsoft's
WebView2 Runtime is missing (rare, even on Windows 10), Duetport says so at start and offers
Microsoft's download page.

Uninstalling keeps your sign-ins and settings. To remove them too, delete
`%LOCALAPPDATA%\Duetport` after uninstalling.

The installer is not code-signed yet, so Windows SmartScreen may warn the first time. Check the
`.sha256` file next to the installer on the releases page if you want to verify the download.

## Requirements

- Windows 10 or 11, 64-bit.
- Microsoft Edge WebView2 Runtime (part of Windows 11 and of up-to-date Windows 10).
- Spotify's web player uses the Widevine DRM module that ships inside the WebView2 Runtime.
  Duetport does not add, change or bundle it. Spotify's free tier plays full tracks with ads.

## Using it

- Click **YT Music** or **Spotify** in the sidebar and sign in to each service the first time,
  in the page itself. Duetport never sees or stores your passwords.
- **Home** (top of the sidebar) is where Duetport starts. Click a song in Jump back in to play it
  again in its service; Home stays on screen. Picks from a service's home open there (songs just
  start playing).
- The dock at the bottom always shows what is playing, whichever service is on screen.
- **Hearts** (next to the song in the dock and the mini player): press the playing service's
  heart to like the song there. Press the other service's heart to see its top 5 matches for the
  song, then click **Like** on the right one. Change the words and press **Search** if the right
  song is not listed. Esc, the X or a click outside closes the list.
- **Queue**: press **+** next to a song in the search results (or Shift+Enter on it), the **+** in
  the dock or the mini player for the song playing, or the round **+** that shows on a song row
  when you point at it inside a service's page. The queue button in the dock (with the count)
  opens the panel. In a window at least 900 px wide the panel sits beside the page; narrower, it
  covers the page until you close it (Esc, the X or a click outside).
- **Lyrics**: the microphone in the dock. The panel takes the queue's place, so one of the two is
  open at a time. Esc (with the panel in use), the X or the button again closes it. With the
  keyboard, Up and Down move between the lines of a Spotify song and Enter jumps to one.
- **Sleep timer**: the moon in the dock. It shows the time left while it runs; choose **Off** to
  cancel.
- **Search** (the box at the top of Home, or Ctrl+K anywhere in the window): start typing and both
  lists follow along; no need to press Enter. Use the chips to show only songs, albums, artists,
  playlists or podcasts, the arrow keys to move through results and Enter to pick one. The
  results are what each site's own search page lists, in its own order, so they match what you
  would see there. Each service shows its newest results as soon as it has them, so the faster one
  may be a step ahead. Esc clears the box; Esc again goes back to the service you were in.
- **Settings** (bottom of the sidebar): restyle, mute ads, listening history (with Clear
  history), song pop-ups, close to tray, mini player on top, update check, and buttons to reload
  either service.
- If a sign-in ends on a "There was an issue" page, click **Settings > Reload a service** and
  sign in again from the service's home page.

### Command line

```text
duetport [options]

  --profile <dir>     Keep the web profile, settings and logs in <dir>
                      (default: %LOCALAPPDATA%\Duetport)
  --fixture           Load built-in test pages instead of the real services
  --selftest <file>   Run the built-in checks against the test pages, write a JSON
                      report to <file> and exit (code 0 when every check passed)
  --keep-webview-media-keys
                      Leave WebView2's own media keys on (debugging; gives a second
                      media-controls entry)
  --version           Print the version
  --help              Print this help
```

## Privacy

- Duetport has no analytics, telemetry or accounts of its own.
- Your sign-ins live only in the local web view profile (`%LOCALAPPDATA%\Duetport`), next to
  `settings.json` and a small log (`logs\duetport.log`) that never records track titles,
  page addresses with their parameters, or anything you type into the services.
- Listening history (`history.json` in the same folder: title, artist, artwork link, the track's
  own link and how long you listened) stays on this PC and is never sent anywhere. Turn it off or
  clear it in Settings. The picks on Home are read from each service's home page in its own view
  and are not saved.
- Searches go to each service's own search, exactly as if you typed them on its site. Duetport
  does not store or log what you search for.
- The queue (`queue.json` in the same folder: each song's title, artist, artwork link and its own
  link in its service) stays on this PC. Clear empties it.
- Lyrics are read from the playing service's own page, and only while the lyrics panel is open:
  Duetport then opens the site's lyrics there and closes them again with the panel. They are kept
  in memory for the song playing, and are never saved, logged or sent anywhere.
- Likes are made with each site's own like button in your signed-in page, so they are saved by
  the service like any other like. Duetport saves no list of them (it only remembers, until you
  quit, which songs you liked from the list) and never removes one.
- Duetport itself makes only two kinds of requests: the daily update check to `api.github.com`
  (turn it off in Settings) and, only with song pop-ups on, a copy of the playing song's artwork
  from the service's own image server (YouTube's or Spotify's, the same picture the page shows),
  because Windows only shows local pictures in notifications. The last 8 are kept in the `cache`
  folder. Everything else is the services' own pages talking to their own servers.
- Ads are never blocked or skipped by Duetport. The optional setting only mutes a service while
  it plays an ad, and Skip ad only shows when YouTube offers its own Skip button and acts only
  when you click.

## Building from source

Needs the Rust stable toolchain (MSVC) and the Windows SDK (for the icon and version resource).

```powershell
cargo build --release
cargo test
```

Run the app's built-in checks (temporary profile, no accounts needed):

```powershell
cargo run -p duetport -- --selftest selftest.json
```

Build the installer (needs `cargo install cargo-packager --locked`):

```powershell
cargo packager --release -p duetport
```

Debug builds keep their web view profile in `.webview-profile\` inside the repo, so they never
touch an installed copy's sign-ins. `crates/spike` is the go/no-go spike that preceded 0.1.0:
`cargo run -p duetport-spike --release`.

Layout: `crates/core` (platform-free logic and its tests), `crates/app` (the Windows app),
`assets/frame` (sidebar, Home, search, player dock, settings, mini player), `assets/adapters` (scripts that read each
service's own media data), `assets/themes`, `assets/fixture` (test stand-ins for both services).

## License

[MIT](LICENSE) © Crisp Tech
