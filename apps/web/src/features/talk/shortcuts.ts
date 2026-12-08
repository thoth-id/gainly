import type { FeatureShortcut } from "../types.ts";

export const TALK_SHORTCUTS = [
  { id: "pauseMedia", global: true, spec: { kind: "key", key: "x" }, keys: ["X"], description: "Pause or resume media in music apps and browsers" },
  { id: "privacy", global: true, spec: { kind: "key", key: "b" }, keys: ["B"], description: "Turn Privacy on or off: be right back, mic muted everywhere" },
] as const satisfies readonly FeatureShortcut[];
