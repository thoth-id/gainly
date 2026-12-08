import type { FeatureShortcut } from "../types.ts";

export const AUDIO_SHORTCUTS = [
  { id: "toggleControls", spec: { kind: "key", key: "k" }, keys: ["K"], description: "Switch between faders and knobs" },
  { id: "toggleMute", spec: { kind: "key", key: "m" }, keys: ["M"], description: "Mute or unmute the focused fader or knob" },
  { id: "cycleListen", spec: { kind: "key", key: "l" }, keys: ["L"], description: "Cycle what the headphones play: Personal, Chat, Stream, none" },
  { id: "focusStrip", spec: { kind: "digit", shift: true }, keys: ["Shift", "1-9"], description: "Focus channel strip 1 to 9" },
  { id: "prevMix", spec: { kind: "key", key: "[" }, keys: ["["], description: "Focus the previous mix in the strip" },
  { id: "nextMix", spec: { kind: "key", key: "]" }, keys: ["]"], description: "Focus the next mix in the strip" },
] as const satisfies readonly FeatureShortcut[];
