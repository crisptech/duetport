# Duetport

<img src="assets/icon-256.png" alt="" width="72" align="right">

Your YouTube Music and Spotify accounts in one Windows window.

Duetport shows each service's own web player, one at a time, inside a single app with a shared
sidebar, one now-playing bar, one entry in Windows media controls, a tray icon and a small
always-on-top player. You sign in with your own accounts. Nothing is downloaded, unlocked or
copied: playback, ads and account limits are exactly what the services' own websites give you.

> **Unofficial.** Duetport is an independent open-source project by Crisp Tech. It is not
> affiliated with, endorsed by or sponsored by Spotify AB, Google LLC or YouTube. "Spotify",
> "YouTube" and "YouTube Music" are trademarks of their owners and are used here only to say
> which websites the app can open.

![Duetport playing in its Spotify view (shown with the built-in test pages)](docs/screenshots/main.png)

![Searching both services at once (shown with the built-in test pages)](docs/screenshots/search.png)

<img src="docs/screenshots/mini.png" alt="The mini player" width="416">

## Features

- **Both services, one window.** Switch between YouTube Music and Spotify from the sidebar. Both
  stay loaded and signed in, so switching is instant and the hidden one keeps playing.
- **Search both at once, as you type.** One search box (Ctrl+K) runs what you have typed so far in
  each service's own search and shows both result lists side by side, updating as you type.
  Explicit songs carry the services' own E mark. Pick a song to play it, or an album, artist or
  playlist to open it, in its own service. Playback keeps going while you search.
- **One now-playing bar** with artwork, title, artist, progress and play/pause, next and previous
  for whichever service is playing.
- **One at a time.** Starting playback in one service pauses the other.
- **Media keys and Windows media controls.** One entry, named Duetport, follows whichever service
  is playing. Keyboard media keys and the taskbar's media flyout control it.
- **Per-service mute** from the bar, without touching the other service.
- **Mute ads (optional, off by default).** Mutes a service while it plays an ad. The ad still
  plays; nothing is blocked or skipped. This may be against the services' terms; it is your call.
- **Tray icon** with play/pause, next, previous, mini player and quit. Optionally keep playing when
  the window is closed.
- **Mini player** that stays on top of other windows (can be turned off).
- **Light restyle** of each service's page (thin scrollbars, rounded artwork, clearer focus
  rings), with a switch to turn it off.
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
- The bar at the bottom always shows what is playing, whichever service is on screen.
- **Search** (top of the sidebar, or Ctrl+K anywhere in the window): start typing and both lists
  follow along; no need to press Enter. Then pick a result. The results are what each site's own
  search page lists, in its own order, so they match what you would see there. Each service shows
  its newest results as soon as it has them, so the faster one may be a step ahead. Esc closes
  search.
- **Settings** (bottom of the sidebar): restyle, mute ads, close to tray, mini player on top,
  update check, and buttons to reload either service.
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
- Searches go to each service's own search, exactly as if you typed them on its site. Duetport
  does not store or log what you search for.
- The only request Duetport itself makes is the daily update check to `api.github.com`
  (turn it off in Settings). Everything else is the services' own pages talking to their own servers.
- Ads are never blocked. The optional setting only mutes a service while it plays an ad.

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
`assets/frame` (sidebar, bar, settings, mini player), `assets/adapters` (scripts that read each
service's own media data), `assets/themes`, `assets/fixture` (test stand-ins for both services).

## License

[MIT](LICENSE) © Crisp Tech
