# 0043. Push-to-talk on any channel

- Status: Accepted
- Date: 2026-12-13

## Context

Push-to-talk and the Talk overlay (ADR-0030) only act on the Mic channel's sends. Other voices have the same need: a Discord app channel that should reach the call only while a key is held, or a second voice source that should join the Mic's talk. The effect chain of ADR-0042 runs before the split into mixes, so it cannot make a channel silent in one mix only.

## Decision

- Push-to-talk is stored per channel and mix, on the send: `channel.sends[mix].pushToTalk` (boolean, default false). Removing a channel removes its push-to-talk with it, with no separate list to clean up. `talk.pushToTalk` is removed from the state.
- State version 12. A file from version 11 or older has its `pushToTalk` mix list moved to the Mic's sends in those mixes; the old top-level field is dropped from the stored file. The previous file is kept as `state.json.bak` as for every migration.
- `setPushToTalk { mix, enabled, channel? }`: `channel` absent means the Mic, so older clients and the Stream Deck plugin keep working. An unknown channel is an error.
- `talk { open, close, latched, target? }`: `target` is `{ "channel": "<id>" }` or `"allPushToTalk"`; absent means the Mic. `allPushToTalk` is the Mic plus every channel with push-to-talk in at least one mix, read each time the gains are set. `active.target` always holds the resolved value so clients can show which channels are on air. A talk naming an unknown channel is an error; removing the channel a talk targets (a single `channel` target) ends that talk and its release hold, so a re-created id never joins it; an `allPushToTalk` talk goes on without it.
- Effective send of channel C in mix M, first rule that applies: the privacy mute (Mic only); if the talk in progress or its release hold targets C, a `close` of M silences and an `open` of M plays even when muted; C's push-to-talk in M silences; the stored mute silences; otherwise it plays. The 15 ms ramp and the 200 ms release hold apply to every channel a talk can reach, and the ramp to every channel with push-to-talk.
- With `allPushToTalk`, a `close` of a mix silences every reached channel in that mix, including one that has push-to-talk only in other mixes; an `open` plays them all there.
- Stays Mic only: Privacy, the "you're muted" detector (`mutedSpeech`) and the on-demand mic (ADR-0018). A send in push-to-talk still counts as wanting its source, and an `open` of a muted send wants it too, for any channel, so the first word is not lost.
- Web: push-to-talk is enabled per mix from the channel's options menu (a group per visible mix with checkable Push to talk and Mute items). A send that has it shows a mic icon left of its mute toggle, which turns it off and shows on air while a talk reaches the channel in that mix.
- A talk still belongs to its WebSocket connection and ends with it or with the call.
- The audio thread is unchanged (ADR-0003): the control thread writes the same target, send-gain and ramp cells it writes today, now for every channel.

## Consequences

- Supersedes the Mic-only parts of ADR-0030. Older clients that send no `channel` or `target` behave as before.
- A client that read `talk.pushToTalk` must read the Mic's `sends[mix].pushToTalk` instead; `talk.active` gained a required `target`.
- An older build cannot read version 12 and falls back to the last version 11 backup.
- One talk at a time still holds: targeting one channel replaces a talk for the Mic. "All push-to-talk channels" is the way to move several at once.

## Rejected

- Push-to-talk as an effect in the chain: the chain runs before the split into mixes, so it would silence every mix instead of one.
- Per-send effects in general: a second chain per mix multiplies the engine work (ADR-0042) for one gate.
- A list of channel and mix pairs in `talk`: needs cleanup when a channel is removed and is easy to leave stale.
