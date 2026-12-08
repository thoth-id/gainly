import type { FeatureShortcut } from "../types.ts";

export const SETTINGS_SHORTCUTS = [
  { id: "help", global: true, first: true, spec: { kind: "key", key: "?", shift: "any" }, keys: ["?"], description: "Show keyboard shortcuts" },
  { id: "theme", global: true, spec: { kind: "key", key: "t" }, keys: ["T"], description: "Cycle theme: system, light, dark" },
  { id: "devMode", global: true, spec: { kind: "key", key: "d" }, keys: ["D"], description: "Turn dev mode on or off: show internal ids and copy them" },
] as const satisfies readonly FeatureShortcut[];
