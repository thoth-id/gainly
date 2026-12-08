# Gainly

Audio mixer and video scenes for macOS, controlled from a web page and a Stream Deck+. One virtual mic for calls, one for streaming, per-app volumes, a soundboard and switchable scenes.

Needs macOS 15 or later on Apple silicon.

## Quickstart

### 1. Build

There is no download yet, so build the installer on your Mac. You need Xcode command line tools, [Rust](https://rustup.rs), [mise](https://mise.jdx.dev), pnpm and an Apple developer account to sign the app.

```sh
git clone --recursive https://github.com/thoth-id/gainly.git
cd gainly
mise install
cp signing.example.toml signing.local.toml
platforms/macos/packaging/build-pkg.sh
```

Before the last command, fill in `signing.local.toml` with your Team ID and signing identity (the file explains where to find them). The pkg lands in `platforms/macos/packaging/build/dist/`. It is not notarized, so use it on your own Macs only.

### 2. Install

1. Open `Gainly-<version>.pkg` and follow the installer. It asks for an admin password because it installs an audio driver; your sound drops for about a second when the driver loads.
2. In the Customize step, choose what to install:
   - **Gainly**: the app and its audio driver. Always installed.
   - **Start at login**: starts Gainly now and at every login. On by default. Without it, open Gainly from Applications when you need it.
   - **Stream Deck plugin**: on by default when the Stream Deck app is installed. Stream Deck asks you to confirm.
3. Gainly has no window: open http://127.0.0.1:47811/ in your browser and bookmark it.

### 3. Allow access

macOS asks the first time Gainly needs each one. Allow them, or the matching feature stays silent:

- Microphone, for your mic channel.
- System audio recording, for the System channel and per-app channels.
- Camera and Screen Recording, for video scenes.
- Bluetooth, only when you connect headphones from Gainly.
- Automation, one prompt per app, only when you use Pause media. Browsers also need "Allow JavaScript from Apple Events" turned on in their developer settings.

You can review them later in System Settings > Privacy & Security.

### 4. Pick your devices

In the Devices view (key `5`), choose your real mic and your headphones. Then, in System Settings > Sound > Output, choose **Virtual Output**, so everything the Mac plays goes through the mixer.

In other apps, choose:

| App | Setting | Device |
| --- | --- | --- |
| Discord, Meet, Zoom, Teams | Microphone | Virtual Chat |
| OBS or other streaming app | Audio input | Virtual Stream |

### 5. Mix

The Audio view (key `1`) has one row per channel (Mic, System, Soundboard, Alerts) and one column per mix:

- **Personal**: what you hear in your headphones.
- **Chat**: what people in your call hear.
- **Stream**: what your stream hears.

Change a volume or turn a send off to keep a sound out of one mix, for example music in Personal and Stream but not in Chat. Use Add channel to give an app (Spotify, a browser, a game) its own row.

Other views: Flow `2`, Soundboard `3`, Video `4`, Devices `5`, Now playing `6`. Press `?` for every shortcut.

### 6. Scenes and screen sharing

The Video view (key `4`) has three scenes: Cam, Screen + Cam and Be right back. Press F1 to F9 to switch scene. Press `O` to open the output window, then share that window in your call app; switching scenes changes what people see.

### 7. Stream Deck (optional)

If you chose the plugin in the installer, it is already there. Otherwise double-click `Gainly.streamDeckPlugin` with the Stream Deck app installed. Drag the Gainly actions onto keys and dials: volume per channel, mute, scenes, soundboard, talk and privacy. The plugin finds Gainly by itself.

### Uninstall

In Terminal:

```sh
sudo /Applications/Gainly.app/Contents/Resources/uninstall.sh
```

This removes the app, the audio driver, the login item and the Stream Deck plugin, and keeps your settings. Add `--purge` to also delete settings and logs and reset the privacy permissions. Then set System Settings > Sound > Output back to your speakers or headphones.

## Development

Build steps for each part (app, driver, installer) are in [platforms/macos/packaging/README.md](platforms/macos/packaging/README.md). Design decisions are in [docs/adr/](docs/adr/) and the control API in [docs/protocol.md](docs/protocol.md).

## License

MIT, see [LICENSE](LICENSE).
