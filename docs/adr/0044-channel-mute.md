# 0044. Channel mute

- Status: Accepted
- Date: 2026-12-13

## Context

A send mute silences a channel in one mix. To silence a channel everywhere a client had to set the three send mutes and remember the old values to restore them, which the Stream Deck "mute channel" key and the web mute button both want. That memory lives in one client and is lost on a restart or in another client.

## Decision

- Each channel has `muted: boolean` (default false), stored in `state.json` as part of the channel. It is a separate flag: the send mutes are never touched, so turning it off restores exactly what was there before.
- `setChannelMute { channel, muted }`; an unknown channel is an error. It works on every channel, the Mic included. It is separate from the Mic's power (`mic.enabled`), which closes the device.
- No state version bump: the field has a default, so older files load unmuted and no data moves. An older build reading a new file ignores the field and plays the channel.
- Effective send, first rule that applies: the channel mute silences every mix and wins over a talk's `open`, so a muted channel stays silent during a talk; Privacy (Mic only) next; then the rest of ADR-0043. The change ramps like a send mute, and like it, the Mic's 15 ms ramp applies.
- On-demand capture (ADR-0018, ADR-0019): a muted channel does not want its source for its sends, as when all its sends are muted.
- The muted-speech detector (ADR-0030) counts a muted Mic as silent in Chat, like a stored chat send mute, so "You're muted" warns.
- The Stream Deck mute key gets an "All mixes" option that sends `setChannelMute`; the web mute button on a channel does the same.

## Consequences

- Clients can show a channel as muted without reading three send mutes, and a send mute set while the channel is muted takes effect when it is unmuted.
- Two mute states per channel (channel and send) can confuse; clients show the channel mute as the stronger one.
- An older build ignores the flag, so a channel muted by a newer build plays after a downgrade.

## Rejected

- Setting every send mute and remembering the old values in the client: loses the state across clients and restarts.
- A state version bump with a migration: nothing to migrate.
