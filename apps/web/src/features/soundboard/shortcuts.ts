import type { FeatureShortcut } from "../types.ts";

export const SOUNDBOARD_SHORTCUTS = [
  { id: "stopSounds", spec: { kind: "key", key: "." }, keys: ["."], description: "Stop all sounds" },
] as const satisfies readonly FeatureShortcut[];
