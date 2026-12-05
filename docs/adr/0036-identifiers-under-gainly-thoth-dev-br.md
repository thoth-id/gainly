# 0036. Identifiers under gainly.thoth.dev.br

- Status: Accepted
- Date: 2026-12-07
- Amends: ADR-0008 (the identity values, once)

## Context

The identity values in `branding.toml` (bundle IDs, device UIDs, Stream Deck plugin UUID, support folder) still use the reverse-DNS root of the `mixer` codename. The product is Gainly and its domain is `gainly.thoth.dev.br`. Nothing has been given to anyone else yet, so this is the last cheap moment to change them, as ADR-0008 asks.

## Decision

- Every identity value under the codename root moves to the reverse-DNS root `br.dev.thoth.gainly` (for example `br.dev.thoth.gainly.device.mic`). Opaque values with no name in them stay: the driver factory UUID, the clock domain, the team ID, the driver bundle file name and entry point.
- The old values were listed under `legacy_ids`, and a one-time migration ran (removed before the first public release, see Consequences):
  - The core, on start, renames `~/Library/Application Support`, `~/Library/Logs` and `~/Library/Caches` folders named after the old support folder to the new name when the new one does not exist yet.
  - `install-app.sh` removes the old LaunchAgent and the old Stream Deck plugin folder, and the driver is reinstalled in place (same file name).
  - Stream Deck profiles that use the old plugin UUID are rewritten to the new one by a script the user runs with Stream Deck closed.
- From now on the identity values are frozen again under ADR-0008.

## Consequences

- macOS asks again for Microphone, Camera, Screen Recording, System Audio Recording, Bluetooth and Automation, because they are tied to the bundle ID.
- Apps that remembered Virtual Chat, Virtual Stream or Virtual Output by UID (Discord, Meet, Zoom) fall back to another device until the user picks them again.
- The migration code (`legacy_ids`, the startup folder rename, the Stream Deck profile script and the old-name removal in the install scripts) was removed before the first public release, because no install had the old names.

## Update 2026-12-08: the remaining "mixer" names

Before the first pkg goes to anyone else, the names that still carried the old codename move to Gainly too:

- Driver bundle `MixerAudio.driver` becomes `GainlyAudio.driver`, entry point `GainlyAudioEntryPoint`. The factory UUID, bundle ID and device UIDs stay, so apps keep their device choice. Two bundles with the same factory UUID would publish the same devices, so `legacy_ids.driver_bundle_names` lists the old name and the driver `install.sh`, the pkg and both uninstallers remove it.
- Web UI settings in `localStorage` move from `mixer.*` to `gainly.*`; `index.html` copies the old keys once before the app loads.
- Token cookie `gainly_token` (the old cookie is ignored, the page sets the new one), env vars `GAINLY_API_PORT`, `GAINLY_SUPPORT_DIR` and `GAINLY_TOKEN_FILE`, Objective-C class names `Gainly*`, and the `data-gainly-paused` attribute that Pause media sets on web pages.
- The libASPL submodule is named after its path instead of the old `spikes/` one.

"mixer" stays where it means an audio mixer (`crates/audio/src/mixer.rs`, `MixerParams`).

