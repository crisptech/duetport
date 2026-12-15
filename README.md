# Duetport

Your YouTube Music and Spotify accounts in one Windows window.

Duetport shows each service's own web player, one at a time, inside a single app with a shared
sidebar, one now-playing bar, one entry in Windows media controls, a tray icon and a small
always-on-top player. You sign in with your own accounts. Nothing is downloaded, unlocked or
copied: playback, ads and account limits are exactly what the services' own websites give you.

> **Unofficial.** Duetport is an independent open-source project by Crisp Tech. It is not
> affiliated with, endorsed by or sponsored by Spotify AB, Google LLC or YouTube. "Spotify",
> "YouTube" and "YouTube Music" are trademarks of their owners and are used here only to say
> which websites the app can open.

## Status

Early work. The current build is a spike that checks the basics (sign-in, playback, now-playing
data) before the first release. See [CHANGELOG.md](CHANGELOG.md).

## Requirements

- Windows 10 or 11, 64-bit.
- Microsoft Edge WebView2 Runtime (already present on Windows 11).
- Spotify's web player uses the Widevine DRM module that ships inside the WebView2 Runtime.
  Duetport does not add, change or bundle it.

## Privacy

- Duetport has no analytics, telemetry or accounts of its own.
- Your sign-ins live only in the local web view profile (`%LOCALAPPDATA%\Duetport`).
- Ads are never blocked. An optional setting mutes a service while it plays an ad.

## Building from source

Needs the Rust stable toolchain (MSVC).

```powershell
cargo build --release
cargo test
```

Run the spike:

```powershell
cargo run -p duetport-spike --release
```

Dev and spike builds keep their web view profile in `.webview-profile\` inside the repo, so they
never touch an installed copy's sign-ins.

## License

[MIT](LICENSE) © Crisp Tech
