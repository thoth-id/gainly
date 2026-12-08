# macOS app bundle

Build of the core as `<product_name>.app`, started at login by a LaunchAgent, and the `.pkg` installer that ships it with the audio driver (ADR-0012).

## Build

```sh
platforms/macos/packaging/build-app.sh
```

The cargo binary (crate `app-macos`) is named `app-macos`; the script copies it into the bundle as `<product_name>`. Checks branding, builds the web UI, builds the release binary, assembles `build/<product_name>.app` with an `AppIcon.icns` made from `AppIcon.svg` (sips and iconutil) and signs it (hardened runtime, audio input, camera and Apple Events entitlements). Needs mise (Node, pnpm), the signing identity in the login keychain and `signing.local.toml` at the repo root (copy `signing.example.toml`; ADR-0037).

## Install

```sh
platforms/macos/packaging/install-app.sh
```

Copies the app to `/Applications/<product_name>.app` (an old `~/Applications` copy is removed), writes `~/Library/LaunchAgents/<app_bundle_id>.plist` and loads it. No sudo. It prints each change. It refuses to touch an app installed by the pkg (owned by root): update that one with a new pkg.

## Installer pkg

```sh
platforms/macos/packaging/build-pkg.sh             # builds app, driver and Stream Deck plugin first
platforms/macos/packaging/build-pkg.sh --no-build  # reuses the app and driver already built
```

Writes `build/dist/<product_name>-<version>.pkg` and `build/dist/<product_name>.streamDeckPlugin`. Version and minimum macOS come from `generated/Info.plist`; Apple silicon only. The installer opens on its Customize step with three choices, one component pkg each, whose scripts live in `pkg/<component>/`:

- `app` (required, receipt `<app_bundle_id>.pkg`): the app in `/Applications` and the HAL driver in `/Library/Audio/Plug-Ins/HAL`. `preinstall` stops the running app and removes its LaunchAgent; `postinstall` restarts `coreaudiod` only when the driver changed.
- `login` ("Start at login", on by default, no payload): writes and loads the LaunchAgent for the user at the console.
- `streamdeck` ("Stream Deck plugin", no payload, on by default only when `/Applications/Elgato Stream Deck.app` exists): opens the plugin file with the Stream Deck app, which asks the user to confirm.

The pkg is signed when a "Developer ID Installer" identity is in the keychain and unsigned otherwise. It is not notarized yet, and the app inside is signed with the Apple Development identity, so build it on the Mac you install it on; there is no published release yet.

`build-app.sh` puts `pkg/uninstall.sh` in the app as `Contents/Resources/uninstall.sh` with the identifiers filled in. It removes everything the pkg installed, the LaunchAgent, the Stream Deck plugin and the receipt; `--purge` also removes state and logs and resets privacy permissions:

```sh
sudo /Applications/<product_name>.app/Contents/Resources/uninstall.sh [--purge]
```

## Uninstall

Removes the app bundle and the LaunchAgent. With `--purge` it also removes state and logs.

```sh
platforms/macos/packaging/uninstall-app.sh          # keeps state
platforms/macos/packaging/uninstall-app.sh --purge  # also removes state and logs
```

## Permissions

On first use macOS asks for the microphone, the camera, audio capture and, for Pause media, Automation: one prompt per app it controls (Spotify, Music, Safari, Chrome and so on, ADR-0026). Browsers also need their "Allow JavaScript from Apple Events" setting on to pause pages. Review Automation in System Settings > Privacy & Security.

## Where things live

- State and token: `~/Library/Application Support/<support_dir_name>/`
- Logs: `~/Library/Logs/<support_dir_name>/launchd.log`
- UI: http://127.0.0.1:47811/ (the `[api] port` in `branding.toml`; the env var named `<CODE_NAME>_API_PORT` overrides it, see `code_name` in `branding.toml`)

`generated/` is written by `scripts/brand.py`; edit `branding.toml`, not these files.
