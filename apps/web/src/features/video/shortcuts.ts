import type { FeatureShortcut } from "../types.ts";

export const VIDEO_SHORTCUTS = [
  { id: "goScene", spec: { kind: "fkey" }, keys: ["F1-F9"], description: "Take scene 1 to 9 live" },
  { id: "toggleOutput", spec: { kind: "key", key: "o" }, keys: ["O"], description: "Open or close the output window" },
  { id: "togglePreview", spec: { kind: "key", key: "p" }, keys: ["P"], description: "Show or hide the preview" },
] as const satisfies readonly FeatureShortcut[];
