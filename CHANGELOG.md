# Changelog

All notable changes to Duetport are listed here. Versions follow [Semantic Versioning](https://semver.org/).

## 0.11.0 - 2026-12-25

Play it elsewhere: a song that will not play in its own service plays from another one.

- When a song from the queue, a mix or Jump back in cannot play (its service is switched off or did not load, it is for paid SoundCloud accounts only, or it does not start), Duetport looks it up in your other services. A sure match plays by itself; the dock says where it plays from and why, with **Undo**.
- If songs only look alike (a live take, another artist's upload), nothing is guessed: the queue goes on and **Pick a match** in the dock lists them.
- **Play on another service**, whenever you like: the two arrows on search results and on queue, mix and recent songs, or the service's name next to the artist in the dock. A SoundCloud song for paid accounts only now offers this in the search results.
- Sure means the same title, artist and version. In a test with 30 songs looked up in both other services (60 lookups), 46 were sure and all 46 were the right song; 8 of the other 14 were songs SoundCloud keeps for paid accounts.
- A song from Jump back in that does not start is now noticed (it used to stay silent).
- Settings: "Play a song from another service when it will not play", on by default. It never looks during an ad, and a search you type goes first.

171 unit tests and 305 built-in self-test checks pass (0.10.0: 154 and 282). Against 0.10.0 (interleaved runs on the built-in test pages, all three services on, on a PC in use): no measurable difference in start time (window ready in 0.92 s, 1.01), idle CPU (0.29%, 0.24%) or memory (428 MB right after the start, 420). Installer 2.11 MB (2.08).

## 0.10.0 - 2026-12-25

Mixes: playlists of your own, across every service.

- **Your mixes** on Home: playlists that can hold songs from YouTube Music, Spotify and SoundCloud together. Play one, shuffle it, or add it to the queue. Open a mix to rename it, reorder it (drag, or Alt+Up/Down), remove songs, or delete it (Duetport asks first). Up to 100 mixes with 200 songs each, kept only on this PC.
- Playing a mix takes the place of the songs waiting in the queue; **Put them back** in the queue panel brings those back.
- Four ways to fill one: save the queue as a mix, **Add to a mix** in the dock and the mini player for the song playing, **Add songs** in an open mix (from then on every **+** adds to that mix, until you press Done), or make one from an album or playlist page.
- **Make a mix from this page**: with an album or playlist on screen, press Add to a mix in the dock and Duetport reads up to 200 of its songs into a new mix. It says so when some are missing.
- Export a mix to a file and import one, through Windows' own file dialogs.
- Songs in a mix have a heart too, to like them on any service you have on.
- The play symbols on Home's service cards are easier to see on their colors, long song titles no longer push the play counts out of the card in Your listening, and its percentages always add up to 100.
- In a small window Home shows its service cards as slim rows, so all of them and your mixes fit. At the smallest size the third card used to be cut in half, with the mixes out of sight.
- Fixed: picking a second YouTube Music song (or searching there) within 1.5 s of the first could bring the first one back.
- Fixed: with songs waiting in the queue, a song on a hidden page that ended in half a minute of silence was not stopped at its end, and the service could then start a song of its own over the queue's next one.
- Fixed: words typed into the search before a service had finished loading were lost, and that service then said it did not answer in time. They are now asked again as soon as its page is there.

154 unit tests and 282 built-in self-test checks pass (0.9.0: 143 and 247). Against 0.9.0 (interleaved runs on the built-in test pages, all three services on): window ready in 0.73 s (0.76), idle CPU no higher (0.11% against 0.18%), memory the same (282 against 280 MB). Installer 2.08 MB (2.04).

## 0.9.0 - 2026-12-25

Discord status, a Skip ad that takes one press, and hearts on every song on Home.

- Discord status (optional, off by default): your Discord profile shows "Listening to Duetport" with the song playing, its artist, album, cover, progress and which service it plays on. Turn it on in Settings; it needs the Discord app running on this PC. It goes away 5 seconds after you pause, at once when an ad starts, and when you quit Duetport. Settings says whether Discord was found, and Duetport picks it up again by itself when Discord restarts.
- **Skip ad now takes one press, from anywhere.** When YouTube offers its Skip button, that button itself appears in the dock (or in the mini player while the main window is hidden or behind another one), whatever you are looking at. Press it and the ad is over; you stay where you are. With the YouTube Music page on screen, its button moves into the dock the moment your pointer reaches Skip ad there; the page holds still until you have pressed or moved away, and the ad plays on. In the dock and the mini player it looks like Duetport's own button, not like a cutout of the ad. Before, Skip ad only brought up the YouTube Music page, and with that page already on screen it seemed to do nothing: YouTube takes a skip only from a press on its own button.
- **Like songs from Home.** Every song on Home (Jump back in, Your listening, the services' picks) and in the search results has a heart when you point at it. It lists the matches on the song's own service, and buttons at the top of the list switch to any other service you have on.
- **Like as many matches as you want.** The list a heart opens stays open after a like, so you can like all 5 songs, also in quick clicks one after another. It closes when you click outside it, press Esc or its X. Before, it closed by itself after the first like. A like the service did not take says "Try again" on its row.
- Fixed: on a busy PC, a service you were not looking at could take many seconds to answer a search, or not answer at all. Windows gave hidden pages the lowest priority; they now keep the normal one. In a test with the CPU kept busy, 48 of 48 searches were answered in time, against 25 of 48 before.
- Fixed: a volume above 100% was shown but not used after Duetport started again, or after a service's page loaded again, until you moved the slider.
- The licenses of the code built into Duetport now come with it, in `THIRD-PARTY.md` next to the program.

143 unit tests and 247 built-in self-test checks pass (0.8.0: 134 and 199). Against 0.8.0 (median of 10 interleaved runs on the built-in test pages, all three services on): 359 MB private memory (356), idle CPU the same (0.21% against 0.20%), window ready in 0.84 s (0.82). With Discord status on, memory and idle CPU stay the same. Installer 2.03 MB (1.98).

## 0.8.0 - 2026-12-21

SoundCloud as a third service, one heart, one volume center.

- SoundCloud next to YouTube Music and Spotify: in the sidebar, search (a third column), Home (its card, picks and listening stats), the mixed queue, the player dock, the mini player, the tray and Windows media controls. Sign in with your own account in its page. A free account plays full songs with ads; songs that need SoundCloud Go+ are marked in the search results. SoundCloud shows no lyrics, and the lyrics panel says so. Tried on the real site (muted): 20 of 20 songs started, after a median 2.8 s and at most 5.3 s when no ad came first; 10 of 10 paused songs asked for again played from their start; 20 of 20 jumps landed within 0.01 s of the chosen place; 20 of 20 queue hand-offs in and out of SoundCloud went through (next song after a median 1.2 s into SoundCloud, 0.4 s from it into YouTube Music, 2.6 s into Spotify); its songs were paused at most 0.22 s before their end, and no site started a song of its own. Duetport's in-page **+** showed on all 45 playable song rows sampled, over no button or link.
- A switch per service in Settings. A service that is off is not loaded at all and is gone from the sidebar, search, Home, the hearts and the volume center; you stay signed in to it. At least one stays on.
- One heart in the dock and the mini player, in the color of the service that is playing. Point at it (or reach it with Tab) and the other services' hearts slide out to its left, over the song's title.
- One speaker in the dock in place of a speaker per service. It is for the service in the dock (scroll on it to change that one's volume); click it for the volume center, with every service's mute, level and "muted during an ad".
- Volume up to 200% for each service. Past 100% Duetport raises the page's own sound, and a limiter holds loud songs back to keep distortion down; at 100% or less the sound is untouched. Signal level measured on the real sites at 200%: YouTube Music and Spotify 2.1 times the page's own, SoundCloud 1.6 times on a song that was already near the maximum.
- Home's **Your listening** has **Top albums** next to top artists and songs. Click a song there to play it again, or an artist or album to look it up in every service.
- A hidden or minimised service no longer slows down after 5 minutes: Duetport switches off the browser engine's once-a-minute limit on hidden pages, which made SoundCloud stop between parts of a song. In 11 minutes minimised: no stops, against 5 before.
- Fixed: a heart for another service found no songs. YouTube Music moved its like into each song's menu, and Spotify shows a song's like button only on a page that is drawn, which a hidden page is not (both seen 2026-12-20). It lists 5 matches on each site again (0 before).
- Fixed: closing the list of matches and pressing a heart again right away could search forever, because the service's page was still stepping back. In a test of quick presses 5 of 10 lists found songs before, 20 of 20 now.
- Fixed: the sleep timer's choices could be hidden behind a service's page. They now open inside the dock.

134 unit tests and 199 built-in self-test checks pass (0.7.0: 129 and 141). Against 0.7.0 (median of 5 interleaved runs on the built-in test pages): with all three services on, the window is ready in 585 ms (495) and uses 324 MB private memory (285); with SoundCloud switched off, 538 ms and 299 MB. Idle CPU 0.02% (0.03%). On the real sites, idle and hidden for over 5 minutes, all three together take 0.08% (0.02% with the browser's limit on hidden pages still on). Installer 1.98 MB (1.94).

## 0.7.0 - 2026-12-19

Jump within Spotify songs.

- The dock's progress bar now moves Spotify songs too: drag it, click on it, or use Left and Right for 5 seconds. Before, it only worked for YouTube Music. Duetport moves Spotify's own position slider, so it works while Spotify is paused or not on screen as well. Tried on the real site (muted): 20 of 20 jumps landed within 0.2 s of the chosen place and the song went on from there (or stayed paused). Spotify takes 0.5 to 0.7 s to get there.
- During an ad the progress bar only shows progress, in both services. For YouTube Music it could be dragged during an ad before.

129 unit tests and 141 built-in self-test checks pass (0.6.0: 129 and 134). Startup, idle CPU and memory are unchanged against 0.6.0 (median of 7 interleaved runs on the built-in test pages: window ready in 440 ms against 454, 0.01% CPU with both, 283 MB private memory against 293). Installer 1.94 MB, as before.

## 0.6.0 - 2026-12-19

Lyrics of the song playing, next to the page.

- Lyrics: the microphone in the dock opens a panel with the playing song's lyrics, in the queue's place (beside the page, or over it in a window under 900 px wide). They come only from the service that plays the song, with its credit line. For Spotify songs the line being sung lights up and stays in view; scroll yourself and it stops following until you press **Follow the song**, and clicking a line jumps there. YouTube Music gives plain text without times, so there you scroll by hand. The panel follows the song, also when the queue goes from one service to the other, and says so when a service has no lyrics for a song, wants you to sign in (Spotify), plays an ad or does not answer.
- Duetport reads lyrics only while the panel is open, keeps them in memory for the song playing, and never saves, logs or sends them. Closing the panel closes the lyrics it opened in the service's page.
- Tried on the real sites (muted) with 10 songs in each service, every song a switch from one service to the other: the right lyrics, or the right "no lyrics" message, 20 of 20 times, after a median 1.0 s and at most 2.0 s. Spotify had lyrics for 8 of the 10, YouTube Music for 3 (it has none for most videos). Lines lit within 0.06 s of their time (Spotify's own highlight: 0.2 to 1.2 s late), and 6 of 6 jumps landed on their line.
- The dock keeps all its buttons in sight down to the smallest window, also with a volume slider open. Under 920 px the sleep timer shows its time left in the tooltip only.
- Fixed: after starting two Spotify songs right after each other, Spotify's page stayed on a song's page instead of going back to where you were.

129 unit tests and 134 built-in self-test checks pass (0.5.1: 120 and 112). Against 0.5.1 (median of 5 interleaved runs on the built-in test pages): window ready in 465 ms (469), idle 0.05% CPU (0.04%), 223 MB private memory (223). With a song playing, the lyrics following it take 0.1 to 0.3% CPU more. Installer 1.94 MB (1.92).

## 0.5.1 - 2026-12-19

Spotify songs start again. Spotify changed its web player on 2026-12-19, which broke parts of 0.5.0.

- Fixed: Spotify songs started from Duetport (the queue, "Jump back in", search results) often did not play, or stopped after a second. Spotify now starts a song by itself when its page opens, so Duetport's own press on Play came on top of it. Duetport now presses Play only when Spotify has not started the song after 4 seconds, and never a button that would pause. Tried on the real site (muted) with 20 queued songs each: 20 of 20 played on, against 10 of 20 with 0.5.0 (first song after launch 5 of 5 against 0 of 5, after a YouTube Music song 10 of 10 against 5 of 10, after another Spotify song 5 of 5 with both). Songs began after a median 1.9 s, at most 5.1 s.
- Fixed: for the song playing in Spotify, the green heart and the **+** in the dock and the mini player did nothing, and new Spotify songs were missing from "Jump back in". Spotify had renamed that part of its page and taken the song's link out of it.
- A queued song that stops by itself in its first 5 seconds gets Play pressed again, at most twice, and never after you paused it. A Spotify song that has not started after 9 seconds, for example because Spotify was still loading, is asked for once more.

120 unit tests and 112 built-in self-test checks pass (0.5.0: 119 and 105). Installer 1.92 MB, as before.

## 0.5.0 - 2026-12-18

One queue for both services, a sleep timer and song pop-ups.

- Queue songs from YouTube Music and Spotify in any mix and they play one after another, each in its own service. Near the end of a song Duetport pauses it (about 0.1 s early, so the service does not start a song of its own) and starts the next queued song in whichever service it is from. The window stays where you are; only the dock changes. Add songs with the **+** next to a song in the search results (or Shift+Enter), the **+** in the dock or the mini player for the song playing, or the round **+** Duetport shows on a song row when you point at it inside YouTube Music or Spotify (search, album and playlist pages). The queue button in the dock opens the queue beside the page (or over it in a window under 900 px wide): drag or Alt+Up/Down to reorder, remove, shuffle, clear, or click a song to play it now. A song you start yourself plays at once and the queue goes on after it; Next goes to the queue while songs wait. When the queue runs out, the service playing carries on with its own picks. Ads are never cut: a queued song waits until the ad is over. The queue (up to 200 songs) is kept when you quit. Tried on the real sites (muted): 13 song ends were paused 0.09 to 0.12 s early (mean 0.105 s) and no site started a song of its own after one; from that pause to the next song playing took a median 0.33 s (at most 0.47 s) into YouTube Music and 1.54 s (at most 1.93 s) into Spotify, 6 hand-offs each way; a 16 s YouTube Music ad met on the way played in full. One Spotify track of 7 never played in Spotify's web player (its page showed Pause but made no sound, also when retried); the queue skips such a song after 20 s and says so. Duetport's in-page **+** showed inside the row, over no button or link, and added the right song on 145 of 145 song rows (YouTube Music 111, Spotify 34).
- Sleep timer: the moon in the dock pauses playback in 15, 30, 45 or 60 minutes, or at the end of the song playing. The dock shows the time left.
- Song pop-ups (Settings, off by default): when the song changes while Duetport is minimised, in the tray or behind other windows, Windows shows a small silent notice with the song, its artist and artwork. Clicking it brings Duetport back. Never for ads, and none while the mini player is open. For the artwork Duetport copies the song's picture from the service's own image server into a small cache (the last 8), because Windows only shows local pictures in notifications.
- Fixed: starting a Spotify song from Duetport less than a moment after another one could play the earlier song again, because Duetport pressed the previous track's Play button before Spotify drew the new one.

Measured on Windows 11, WebView2 159, against 0.4.1 (median of 5 interleaved runs on the built-in test pages): startup unchanged (window ready 481 ms vs 482 ms), idle 0.06% CPU vs 0.07% and 218.7 MB private memory vs 218.8 MB. Installer 1.92 MB (0.4.1: 1.88 MB). 119 unit tests and 105 built-in self-test checks pass (0.4.1: 96 and 84).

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
