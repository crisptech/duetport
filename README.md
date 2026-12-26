# Duetport

<img src="assets/icon-256.png" alt="" width="72" align="right">

Your YouTube Music, Spotify and SoundCloud accounts in one Windows window.

Duetport shows each service's own web player, one at a time, inside a single app with a shared
sidebar, a Home page that searches them all and remembers what you play, one queue and your own
playlists that mix songs from all of them, the playing song's lyrics, one player dock, one entry
in Windows media controls, a tray icon and a small always-on-top player. Use all three or switch
off the ones you do not need. You sign in with your own accounts. Nothing is downloaded, unlocked or
copied: playback, ads and account limits are exactly what the services' own websites give you.

> **Unofficial.** Duetport is an independent open-source project by Crisp Tech. It is not
> affiliated with, endorsed by or sponsored by Spotify AB, Google LLC, YouTube or SoundCloud.
> "Spotify", "YouTube", "YouTube Music" and "SoundCloud" are trademarks of their owners and are used here only to say
> which websites the app can open.

![Duetport's Home: the three services side by side, recently played, listening stats and picks from each service's home (shown with the built-in test pages)](docs/screenshots/home.png)

![Searching three services at once (shown with the built-in test pages)](docs/screenshots/search.png)

![The Spotify view while YouTube Music plays a skippable ad: the page's own Skip button in the dock (shown with the built-in test pages)](docs/screenshots/main.png)

![The queue beside Spotify's page: songs from different services, playing one after another (shown with the built-in test pages)](docs/screenshots/queue.png)

![A mix called Road trip, holding songs from all three services, with Play, Shuffle, Add to queue and Add songs (shown with the built-in test pages)](docs/screenshots/mixes.png)

![A SoundCloud song playing from Spotify because SoundCloud is switched off, with Undo in the dock (shown with the built-in test pages)](docs/screenshots/elsewhere.png)

![Liking a song from Home: its heart lists the top matches, two of them liked here, with a button for every service that is on (shown with the built-in test pages)](docs/screenshots/likes.png)

![The lyrics beside Spotify's page, with the line being sung lit (shown with the built-in test pages and made-up lyrics)](docs/screenshots/lyrics.png)

<img src="docs/screenshots/mini.png" alt="The mini player, with its heart for the playing service and its buttons for mixes and the queue" width="456">

## Features

- **Three services, one window.** Switch between YouTube Music, Spotify and SoundCloud from the
  sidebar. They stay loaded and signed in, so switching is instant and a hidden one keeps playing.
- **Only the services you use.** Each one has a switch in Settings. A service that is off is not
  loaded at all, so it takes no memory, and it is gone from the sidebar, search, Home, the hearts
  and the volume center. You stay signed in to it. At least one stays on.
- **Home.** Duetport opens on Home: one card per service with what it is playing (and its own
  play button), **Jump back in** with the songs you played lately in any service, **Your
  listening** (time this week or all time, split by service, top artists, albums and songs; click a
  song to play it again, or an artist or album to look it up everywhere) and picks from each
  service's own home page.
- **Search them all at once, as you type.** The search box at the top of Home (Ctrl+K) runs what you
  have typed so far in each service's own search and shows the result lists side by side in one
  scrolling page (one under the other in a narrow window), updating as you type. Filter by songs, albums, artists, playlists or podcasts,
  and move through results with the arrow keys. Explicit songs carry the services' own E mark.
  SoundCloud songs that need SoundCloud Go+ say so.
  Pick a song to play it, or an album, artist or playlist to open it, in its own service.
  Playback keeps going while you search.
- **One player dock** with artwork, title, artist, progress and play/pause, next and previous
  for whichever service is playing, tinted in that service's color. Drag the progress bar (or use
  the arrow keys on it) to jump within the song. During an ad the bar only shows progress.
- **Like songs from the dock, in any service.** Next to the song is one heart in the color of the
  service that is playing: red for YouTube Music, green for Spotify, orange for SoundCloud. It
  likes the song there (the site's own like button). Point at it and the other services' hearts
  slide out to its left. Each looks the song up in its service and lists the top 5 song matches; you
  like the right one, or several (or change the search words), so a song you hear on YouTube Music can
  land in your Spotify Liked Songs, and any other way round. A heart is filled when the song is liked
  there. Duetport never likes anything you did not pick and never removes a like; to unlike, use
  the service itself. The mini player has the same heart. The songs on Home and in the search
  results have one too, for every service that is on.
- **One queue for all services.** Queue songs from YouTube Music, Spotify and SoundCloud in any mix and
  they play one after another, each in its own service: near the end of a song Duetport pauses
  it (0.1 to 0.2 s early, so the service does not start a song of its own) and starts the next one
  in whichever service it is from. The window stays where you are; only the dock changes. Add
  songs with the **+** next to a search result (or Shift+Enter on it), the **+** in the dock or
  the mini player for the song playing, or Duetport's **+** that appears on a song row when you
  point at it inside a service's page (search, album and playlist pages). The queue panel
  opens from the dock: drag (or Alt+Up/Down) to reorder, remove, shuffle, clear, or click a song
  to play it now. A song you start yourself plays at once and the queue carries on after it.
  **Next** goes to the queue while songs wait. When the queue runs out, the service playing
  carries on with its own picks. Ads are never cut: a queued song waits until an ad is over. The
  queue (up to 200 songs) is kept when you quit.
- **Mixes: playlists of your own, across every service.** A mix holds songs from YouTube Music,
  Spotify and SoundCloud together. Play it, shuffle it or add it to the queue from Home; open it to
  rename, reorder (drag, or Alt+Up/Down), remove songs or delete it. Fill one by saving your queue,
  with **Add to a mix** in the dock or the mini player, with **Add songs** (every **+** then adds to
  that mix until you press Done), or from an album or playlist page: with the page on screen, press
  **Add to a mix** and pick the page at the top of the list. Songs your account cannot play there
  are left out, and the mix says so. Export a mix to a file, or import one. Up to 100 mixes with 200
  songs each, kept only on this PC.
- **Play it elsewhere.** When a song from your queue, a mix or Jump back in cannot play (its service
  is off or did not load, it is for paid SoundCloud accounts only, or it does not start), Duetport
  looks for it in your other services. A sure match (same title, artist and version, so never a
  live take for a studio song) plays by itself, and the dock says where from, with **Undo**. If
  songs only look alike, the queue goes on and **Pick a match** lists them. You can also choose
  this yourself with the two arrows on a search result or a queue, mix or recent song, or with
  the service's name next to the artist in the dock. It never looks during an ad. Turn the
  automatic part off in Settings.
- **Lyrics of the song playing**, beside the page, from the service that plays it. For Spotify
  songs the line being sung lights up and stays in view; scroll yourself and it stops following
  until you press **Follow the song**, and clicking a line jumps there. YouTube Music gives its
  lyrics as plain text without times, so there you scroll by hand. The panel moves on with the
  song, also when the queue goes from one service to the other. It says so when the service has
  no lyrics for a song (common for videos on YouTube Music) or wants you to sign in first
  (Spotify). SoundCloud shows no lyrics. Duetport looks nowhere else for them.
- **Sleep timer.** The moon in the dock pauses playback in 15, 30, 45 or 60 minutes, or at the
  end of the song playing.
- **Song pop-ups (optional, off by default).** When the song changes while Duetport is minimised,
  in the tray or behind other windows, Windows shows a small silent notice with the song, its
  artist and artwork. Click it to bring Duetport back. Never for ads.
- **Discord status (optional, off by default).** Your Discord profile shows "Listening to Duetport"
  with the song, artist, album, cover, progress and which service it plays on. Needs the Discord
  app running on the same PC (not Discord in a browser). It goes away when you pause, during ads
  and when you quit. Settings says whether Discord was found.
- **Says when a service can't load.** If a service's page can't be reached (offline, blocked),
  Duetport says so with a **Try again** button instead of showing a blank page or "Loading".
- **Skip ad, only when YouTube offers it.** When a YouTube Music ad can be skipped, YouTube's own Skip
  button appears in the dock, or in the mini player while the main window is hidden or behind another
  one. Press it and the ad is over, without leaving what you were looking at. With the YouTube Music
  page on screen, the button moves into the dock when your pointer reaches Skip ad there; the page
  holds still for that moment. YouTube only takes a skip that you press yourself, so Duetport never
  skips or blocks an ad by itself. No skippable
  ads were seen on Spotify's or SoundCloud's free tiers, so the button does not show there.
- **One at a time.** Starting playback in one service pauses the others.
- **Media keys and Windows media controls.** One entry, named Duetport, follows whichever service
  is playing. Keyboard media keys and the taskbar's media flyout control it.
- **Per-service mute and volume** in one place. The speaker in the dock is for the service in
  the dock (the mouse wheel on it changes that one's volume); click it for the **volume center**,
  with a row per service: mute, level and whether an ad is being muted. Each level is remembered
  and works on top of the site's own volume. Levels go up to **200%** for quiet songs: past the
  mark in the middle (100%) the sound is boosted, and a limiter holds loud songs back.
  With one service on, the speaker simply mutes it.
- **Mute ads (optional, off by default).** Mutes a service while it plays an ad. The ad still
  plays; nothing is blocked. This may be against the services' terms; it is your call.
- **Listening history (on by default)** for Jump back in and Your listening, kept only on this
  PC. Turn it off or clear it in Settings.
- **Tray icon** with play/pause, next, previous, mini player and quit. Optionally keep playing when
  the window is closed.
- **Mini player** that stays on top of other windows (can be turned off).
- **Light restyle** of each service's page (thin scrollbars, rounded artwork, clearer focus
  rings), with a switch to turn it off.
- **Its own look.** YouTube Music is red and white, Spotify green and black and SoundCloud orange
  and black everywhere in the app, each shown as a small record that spins while it plays.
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
- SoundCloud plays nothing until you sign in. A free account plays full songs with ads; songs that
  need SoundCloud Go+ are listed but do not play without it.

## Using it

- Click **YT Music**, **Spotify** or **SoundCloud** in the sidebar and sign in to each service the first time,
  in the page itself. Duetport never sees or stores your passwords.
- **Home** (top of the sidebar) is where Duetport starts. Click a song in Jump back in to play it
  again in its service; Home stays on screen. Picks from a service's home open there (songs just
  start playing).
- The dock at the bottom always shows what is playing, whichever service is on screen.
- **The heart** (next to the song in the dock and the mini player): press it to like the song in
  the service that plays it. Point at it, or reach it with Tab, and the other services' hearts
  slide out to its left; on a touch screen the first tap does that and a second tap likes. Press another
  service's heart to see its top 5 matches for the song, then click **Like** on the right one, or on several: the list stays open. Change the words and press **Search** if the right
  song is not listed. The buttons at the top of the list switch to another service. Esc, the X or a click outside closes the list.
- **Like a song on Home or in the results**: point at it and press its heart, then pick the service at the top of the list.
- **Queue**: press **+** next to a song in the search results (or Shift+Enter on it), the **+** in
  the dock or the mini player for the song playing, or the round **+** that shows on a song row
  when you point at it inside a service's page. The queue button in the dock (with the count)
  opens the panel. In a window at least 900 px wide the panel sits beside the page; narrower, it
  covers the page until you close it (Esc, the X or a click outside).
- **Lyrics**: the microphone in the dock. The panel takes the queue's place, so one of the two is
  open at a time. Esc (with the panel in use), the X or the button again closes it. With the
  keyboard, Up and Down move between the lines of a Spotify song and Enter jumps to one.
- **Volume**: the speaker at the right of the dock. Click it for every service's mute and level
  (0 to 200%); Esc or a click outside closes it.
- **Sleep timer**: the moon in the dock. It shows the time left while it runs; choose **Off** to
  cancel.
- **Search** (the box at the top of Home, or Ctrl+K anywhere in the window): start typing and the
  lists follow along; no need to press Enter. Use the chips to show only songs, albums, artists,
  playlists or podcasts, the arrow keys to move through results and Enter to pick one. The
  results are what each site's own search page lists, in its own order, so they match what you
  would see there. Each service shows its newest results as soon as it has them, so the faster one
  may be a step ahead. Esc clears the box; Esc again goes back to the service you were in.
- **Settings** (bottom of the sidebar): which services are on, restyle, mute ads, listening history (with Clear
  history), song pop-ups, Discord status, close to tray, mini player on top, update check, and buttons to reload
  a service.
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
- Looking a song up in another service (when it will not play in its own, or when you ask) sends
  its title and artist to that service's own search, like a search you type.
- Your mixes (`mixes.json` in the same folder: their names, and the same facts per song). Duetport
  sends them nowhere; a mix leaves this PC only if you export it and share the file yourself.
- Lyrics are read from the playing service's own page, and only while the lyrics panel is open:
  Duetport then opens the site's lyrics there and closes them again with the panel. They are kept
  in memory for the song playing, and are never saved, logged or sent anywhere.
- Likes are made with each site's own like button in your signed-in page, so they are saved by
  the service like any other like. Duetport saves no list of them (it only remembers, until you
  quit, which songs you liked from the list) and never removes one.
- Duetport itself makes only two kinds of requests: the daily update check to `api.github.com`
  (turn it off in Settings) and, only with song pop-ups on, a copy of the playing song's artwork
  from the service's own image server (YouTube's, Spotify's or SoundCloud's, the same picture the page shows),
  because Windows only shows local pictures in notifications. The last 8 are kept in the `cache`
  folder. Everything else is the services' own pages talking to their own servers.
- Discord status is off until you turn it on, because other people see it. While it is on, Duetport
  gives the Discord app on this PC the playing song's title, artist, album, service, times and
  the web address of its cover, and Discord shows them on your profile. With it off, Duetport does
  not contact Discord at all. It never uses your Discord sign-in.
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
service's own media data), `assets/themes`, `assets/fixture` (test stand-ins for the services).

## License

[MIT](LICENSE) © Crisp Tech. The licenses of the code built into Duetport are in
[THIRD-PARTY.md](THIRD-PARTY.md), which the installer also puts next to the program.
