# 0020. Choose what the headphones hear

- Status: Accepted
- Date: 2026-12-05

## Context

The Personal output device (the user's headphones) always played the Personal mix. Elgato Wave Link has a "Listening to" choice: the headphones can play the Chat or Stream mix instead, so the user hears what the other side gets, or nothing at all. Chat and Stream must keep going to Virtual Chat and Virtual Stream unchanged, and ADR-0018 and ADR-0019 open a source only while someone can hear it, so the choice has to take part in that rule.

## Decision

- State has `listen: "personal" | "chat" | "stream" | "none"`, set with `setListen`, stored in `state.json`. A file without it loads as `personal`, so the schema version stays at 4 (an optional field with a default).
- Only the personal output device changes. The engine still computes all three mixes every block (the Personal meters stay live while it is not listened) and pushes the chat and stream mixes to their devices as before. The personal device receives a sum of the three mixes, each with a monitor gain (`MixerParams::set_monitor_gain`, one atomic per mix). The control side sets the listened mix's gain and zeroes the others; the engine ramps each gain linearly across the next block, so a switch is a short crossfade and never a step. The extra buffer is preallocated: the audio thread still does not lock or allocate.
- Monitor level: when Chat or Stream is listened, the mix is heard exactly as its device gets it (its own master volume and mute and the channels' sends are already in it), then the Personal master volume is applied on top as the headphone level, and the Personal master mute still silences the headphones. When Personal is listened the gain is 1, because the Personal master is already in the mix. None sends silence and keeps the device open. This gives the user a loudness control that never changes what the other side hears, and a mute that always means "my headphones are quiet".
- Capture demand: a channel's `personal` reason means it can be heard in the headphones. It holds when the listened mix's send is on (not muted, volume above zero, mix audible) and a personal output is selected; for Chat or Stream the Personal master must also let sound through (not muted, volume above zero). A chat or stream send heard in the headphones therefore opens its source even when no app uses Virtual Chat or Virtual Stream. With `none` there is no `personal` reason. `setListen` counts as a change of the wishes, so the worker hears about it at once.

## Consequences

- The Personal strip's own sends stay editable while another mix is listened, but only the meter shows them; the headphones do not play them.
- Listening to Chat with the Personal master at its default of 1.0 plays the chat mix at full level: the same signal the call gets.
- A source needed only for the headphones (for example the mic while listening to Chat with the Personal send muted) lights the system indicator as it would for the Personal mix.
- Rejected: ignoring the Personal master while listening to another mix. The user would have no loudness control short of the device's own volume.
- Rejected: applying the Personal mute only. A muted Personal mix would stay audible while Chat is listened.
- Rejected: switching the bridge's source with a command to the audio thread. A gain per mix reuses the atomic params and the ramp, and needs no queue entry.
