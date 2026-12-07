# 0026. Pause media with Apple Events and fall back to muting the channel

- Status: Accepted
- Date: 2026-12-06

## Context

One key should pause everything that plays (Spotify, Music, Safari, Chrome, Orion, Firefox, YouTube tabs) and a second press should resume only what it paused. macOS has no public API to pause another app. The system Now Playing controls use the private MediaRemote framework, which Apple restricted in macOS 15.4: processes without a private entitlement get no data and no commands.

## Decision

- The core asks each app through Apple Events, by running `/usr/bin/osascript` as a child process, one per app, in parallel, each killed after 3 s. No new crates. Only apps that are already running are asked, because `tell` launches a closed app.
- Spotify and Music: pause only if `player state is playing`, resume with `play`.
- Safari, Safari Technology Preview and Orion (`do JavaScript <js> in <tab>`), and the Chromium family (`execute <tab> javascript <js>`) run a page script in every tab of every window. The script pauses each `video` and `audio` element that plays, marks it with `data-mixer-paused` and returns the count; resume plays the marked elements and removes the mark. A browser counts as paused only when the total is above zero. This covers YouTube and YouTube Music without per-site code. Media inside cross-origin iframes is out of reach of this script.
- osascript errors are classified from the message: "Allow JavaScript from Apple Events" (Safari, Orion and Chrome all say it) is `javascriptOff`, error -1743 is `notAllowed`, anything else is `failed`. A problem is reported to the user only when the app is making sound. An app that makes sound while its script found nothing (an iframe, Web Audio) gets the mute fallback too. A script that timed out may have paused some tabs, so that browser counts as paused; resume sweeps the marks and is safe either way.
- Any app that is making sound (`AppAudioTap::is_outputting`, sampled before the pause) and was not paused this way, such as Firefox or a browser with scripts off, is silenced by muting the sends of its channel that are unmuted. The core remembers which, and resume unmutes only those that are still muted, so a send the user changed in between is left alone. An app routed to no channel is reported as `notRouted`. Apps that follow System are not muted: that would silence everything else too.
- The platform calls sit behind a `MediaControl` trait (`platform`) with a macOS implementation and a no-op one. They run on a worker thread of their own, never on the audio thread or the control thread. The result returns to the control thread as a message, which applies it as a state change (`mediaPause`, runtime only, in every full state broadcast per ADR-0013).
- Before the script, each app's thread calls `AEDeterminePermissionToAutomateTarget` with no timeout. Pause lets it show the prompt only for apps making sound now (and for Safari, whose sound the audio system attributes to WebKit helpers outside Safari.app, so it cannot be told apart); other apps and every resume ask without prompting and are skipped when the user has not answered yet (-1744). Because the user can take as long as they need to answer, so the user can take as long as they need to answer. Only the script has the 3 s limit: killing osascript under the prompt would cancel it. -1743 is `notAllowed`, -600 (the app quit) drops the app from the results.
- Packaging: `NSAppleEventsUsageDescription` in Info.plist and `com.apple.security.automation.apple-events` in the entitlements, because the hardened runtime blocks Apple Events without it. macOS asks once per target app (TCC Automation); a denied app reports `notAllowed`.

## Consequences

- No private APIs, so it keeps working across macOS releases, but each browser needs the user to turn on "Allow JavaScript from Apple Events", and the first use prompts once per app. The web UI shows which menu to use.
- While the first Automation prompt of an app is open, that pause waits for the answer; other apps are not delayed, but the report is posted when all have answered.
- A resumed page may refuse `play()` without a user gesture; the failure is ignored.
- The mute fallback silences the whole channel, including any other apps routed to it.
- The mutes are saved with the state but the list of what was muted is memory only. A clean shutdown unmutes them; a crash while paused leaves those sends muted until the user unmutes them.
- An app that fails to resume stays listed with its reason, so the Resume button is still there to retry.
- Pausing from the page leaves the app's audio connection open for a few seconds (ADR-0019), so the LIVE badge may stay on briefly.
- Rejected: MediaRemote. Restricted since macOS 15.4.
- Rejected: simulating the media key. It goes to whichever app owns the key, may start a closed player, and cannot tell pause from play.
- Rejected: muting every playing app instead of pausing. The track keeps running and the user loses their place.
- Amendment (ADR-0031): the page script of each tab runs under `with timeout of 1 second` inside the `try`, because a hung tab otherwise holds the browser's script for the AppleEvent default of about 2 minutes and every other tab is lost. A tab that times out is skipped, not counted as an error. Pause and resume still try every tab (the user asked), and a browser script is killed after 6 s instead of 3 s, which leaves room for a few hung tabs; a player keeps 3 s.

Note: the Rust crates lost their `mixer-` prefix (`mixer-model` is now `model`, `mixer-platform-macos` is `crates/platforms/macos`).
