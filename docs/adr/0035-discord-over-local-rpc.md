# 0035. Discord over its local RPC

- Status: Accepted
- Date: 2026-12-07

## Context

Gainly needs a Stream Deck key that sets Discord's input and output devices (Virtual Chat in, the headphones out), like the Elgato Discord plugin does, without using that plugin. ADR-0030 left Discord alone because its RPC is approval-gated. Discord's RPC docs allow an unapproved application for the developers listed as its testers (up to 50), which fits personal use. Selling Gainly with this needs Discord's approval of the application.

## Decision

- A `discord` feature crate talks to the Discord desktop app over its local IPC socket (`$TMPDIR/discord-ipc-0` to `-9`, frames of opcode, length and JSON), on its own worker thread, never on the audio or control thread. No new dependency: `std::os::unix::net::UnixStream`, `serde_json`, and `/usr/bin/curl` for the two OAuth token calls.
- The user creates a Discord application, adds themself as a tester and gives Gainly its client ID and client secret once (web UI settings). They are stored in the support folder in `discord.json`, mode 0600, with the access and refresh tokens. They never appear in `state`.
- Connecting: handshake with the client ID, `AUTHORIZE` with scopes `rpc`, `rpc.voice.read` and `rpc.voice.write` (Discord shows its consent prompt once), the code exchanged for tokens at `https://discord.com/api/oauth2/token`, then `AUTHENTICATE`. The refresh token renews an expired access token without a prompt. A closed or restarted Discord is retried every few seconds while the feature is configured.
- Runtime state `discord` (never saved): status (`off`, `connecting`, `needsAuthorization`, `connected`, `error` with a message), Discord's input and output device ids and the available devices from `GET_VOICE_SETTINGS`, and Discord's own `mute` and `deaf`, kept current through `VOICE_SETTINGS_UPDATE`.
- Commands: `setDiscordApp { clientId, clientSecret }` (empty clears it and drops the tokens), `connectDiscord` (the user's action that may show Discord's prompt), `setDiscordDevices { input?, output? }`, `setDiscordMute { muted }`, `setDiscordDeaf { deafened }`.
- A device given as one of Gainly's own devices (Virtual Chat) is matched to Discord's device id by name, since Discord lists devices by its own ids.
- Stream Deck: a Discord devices key (settings: input and output; press applies both; highlighted when Discord already uses them) and Discord mute and deafen keys that show Discord's real state.

## Consequences

- Discord allows one RPC client to change voice settings at a time: while Gainly is connected, the Elgato Discord plugin cannot change them. When Gainly disconnects, Discord puts back the settings it had before Gainly changed them; Gainly applies the last devices the user chose again when it reconnects.
- Discord's mute and deafen are now reachable, so the earlier ADR-0030 statement no longer holds; Talk and Privacy keep working on Virtual Chat as before and do not drive Discord's mute.
- A product release needs Discord to approve the application, or this feature stays off for other users.
- The client secret lives on the user's disk, readable only by the user.
