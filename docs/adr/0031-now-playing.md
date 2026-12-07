# 0031. Now Playing page from Apple Events and the app taps

- Status: Accepted
- Date: 2026-12-06

## Context

Gainly needs a web page that lists everything playing (Music, Spotify, browser tabs, any app making sound) with artwork, app icons, progress and a pause per item. The system Now Playing data comes from the private MediaRemote framework, closed to third-party apps since macOS 15.4 (ADR-0026). A browser extension would give richer tab data but needs a store release per browser and is a later phase.

## Decision

- Sources, merged into one list of players:
  - Music and Spotify through Apple Events (the Automation permission ADR-0026 already asks for): title, artist, album, artwork, state, position, duration; play, pause, next, previous, seek.
  - Browser tabs through the same page script channel as ADR-0026 (Safari, Orion, the Chromium family, where "Allow JavaScript from Apple Events" is on): one entry per tab with a `video` or `audio` element that has played: tab title, `navigator.mediaSession.metadata` (title, artist, album, artwork URL) when the site sets it, state, position, duration; play, pause, seek.
  - Any other app making sound, from the process taps (`kAudioProcessPropertyIsRunningOutput`): app name and icon only, controlled through its channel (volume, mute).
- Polling runs only while a client watches the page: `watchNowPlaying { enabled }`, owned by the WebSocket connection like a talk (ADR-0030), dropped when it closes. While watched the core refreshes about every 1.5 s, on a worker thread, never on the audio or control thread; clients move the progress bar between refreshes from `position`, `rate` and `updatedAt`. Nothing runs when no one watches, so it never prompts or costs anything in the background.
- No Automation prompt from the readings: they only ask apps the user already allowed (`AEDeterminePermissionToAutomateTarget` without prompting). A browser with scripts off, not allowed, or not asked yet shows one entry for the app with a hint (`javascriptOff`, `notAllowed`, `notAsked`), like the pause report. The prompt comes only from the user's own `allowMediaAccess { bundleId }` on a `notAsked` entry (an "Allow access" button), which asks on the worker thread.
- Artwork: Music's artwork is written by the core to a cache file and served at `GET /artwork/<id>` with the token; Spotify and sites give an `https` URL that the client loads directly.
- Commands go to one player: `mediaControl { player, action: "play" | "pause" | "next" | "previous" | "seek", position? }`. Pause media (ADR-0026) stays as it is.
- Tab controls (amendment): `setVolume` (`volume` 0 to 1), `setMuted`, `skip` (`seconds`, signed) and `setRate` set the picked media element's own `volume`, `muted`, `currentTime` and `playbackRate`; the readings report them (`volume`, `muted`, `rate`) and `Player.capabilities` says which exist. Volume only attenuates: it is the element's, not the system's. `next` and `previous` on a tab click the site's own buttons and exist only for YouTube and YouTube Music while the page shows the button enabled; the list of sites is one constant (`SITE_BUTTONS`). Music and Spotify get `skip` (relative seek) but no volume, mute or speed.
- Runtime state `nowPlaying` (never saved), in the full state broadcast like `mediaPause`.

## Consequences

- No private APIs. Apps that are neither players nor browsers show without title or progress.
- A browser needs the Apple Events JavaScript option once; the planned extension removes that need and adds Firefox.
- One osascript per browser and player per refresh while the page is open; the page shows the data up to 1.5 s late.
- A hung page does not stall a browser: each tab's script runs under `with timeout of 1 second` inside a `try`, so a tab that never answers costs about a second and is read as no media. The polls then skip that tab for 60 s (by window and tab id, or window and position in Safari-style browsers). The per-browser script gets 8 s, room for several hung tabs on the first poll, and a timeout of the whole script keeps the last players of that browser for up to 2 polls.
- A browser whose script fails or times out keeps its last players for up to 2 polls and is not shown as a plain app while that lasts, so the card does not flip between a browser player and "Making sound". Window and tab ids are written as two integer halves, because AppleScript prints ids above 2^29 as `1,414538231E+9`.
