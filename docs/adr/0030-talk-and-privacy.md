# 0030. Talk (push-to-talk, push-to-mute) and Privacy in the core

- Status: Accepted. ADR-0043 supersedes the parts that tie push-to-talk and the talk to the Mic: any channel can have push-to-talk per mix, and a talk can target one channel or all push-to-talk channels. Privacy, the muted-speech check and the on-demand mic stay as written here.
- Date: 2026-12-06

## Context

Streamers need one Stream Deck key for push-to-talk to a call while the stream always hears them, talking only to the call or only to the stream, and a cough key, plus a Privacy key (cut to Be right back, mute the mic everywhere, restore after). A Stream Deck Multi Action cannot do this: it fires only on key down, runs its steps one after the other, and its key cannot show the real state. Discord's own mute is out of reach without its approval-gated RPC, so Gainly decides when the voice reaches the call (Discord gets Virtual Chat with voice activity at a low threshold).

## Decision

- Talk is a runtime overlay on the mic channel's sends, not a change of the stored mutes. `talk { open, close }` (mix lists) starts a talk: the mic send to each mix in `open` plays even if muted, each mix in `close` is silent. `stopTalk` ends it. One talk at a time; a new one replaces it. It is never saved.
- Push-to-talk mixes are stored: `setPushToTalk { mix, enabled }` (state v7, `talk.pushToTalk`). In such a mix the mic is silent unless a talk opens it. This is the rest state that "PTT on Call" needs, set once, so a Talk key never changes stored state when it appears.
- Effective mic send in a mix: the privacy mute wins, then `close`, then `open`, then push-to-talk, then the stored mute. A talk that is open when Privacy turns on ends at once, and a talk started during Privacy does not open the mic.
- Fades: talk and privacy changes ramp the mic sends over 15 ms instead of one device block, so opening and closing never click. Ending a talk keeps `open` mixes open for 200 ms more (release hold), so the end of a word is not cut; `close` mixes reopen at once. The cells are written one after the other on the control thread; a block may see part of a change, which the 15 ms ramp hides.
- Tap or hold is decided by the client: a press shorter than about 300 ms latches the talk and the next press ends it. The core marks a talk as `latched` only for display.
- A talk belongs to the WebSocket connection that started it. When that connection closes (the plugin crashed, the Stream Deck app quit), the core ends the talk. A talk started over HTTP has no owner.
- On-demand mic (ADR-0018): a mix in `pushToTalk` counts as wanting the mic while its virtual device is in use, so the mic is already open when the key is pressed and the first word is not lost. An explicitly muted send still closes the mic as before.
- "You're muted": on each control tick the core checks the mic's input peak. When it stays above -40 dBFS for 300 ms while Virtual Chat is in use and the mic is silent in the chat mix (push-to-talk, privacy, a close, or a stored mute while the mic is open for another mix), `talk.mutedSpeech` turns true until 1 s after the speech stops. It only works while the mic is open.
- Privacy: `setPrivacy { enabled }`. On: remember the active scene, switch to `privacy.sceneId` (stored, default `brb` when it exists), mute the mic in every mix. Off: restore the remembered scene if it still exists and lift the mute. Runtime only: a restart starts with Privacy off. If the user picks a scene while Privacy is on, that choice stays when it ends. If the remembered scene is removed, the scene that takes its place is restored instead (none when that is the privacy scene).
- When a call ends (Virtual Chat no longer in use, after the ADR-0018 hold), the core ends any talk, so no latched talk stays for the next call. It does not turn Privacy off: that would make the mic live and change the scene without the user doing anything.
- Ducking is left for later; the `talk` command can gain a field without breaking clients.

## Consequences

- Others in the call see no Discord mute icon; they hear silence.
- A Talk key and the web UI share one overlay, so two keys held at once do not mix: the last press wins.
- Privacy stays on after a call until the user turns it off.
- State v7: an older build falls back to its last v6 backup and loses `talk.pushToTalk` and `privacy.sceneId`.
