import { storageKey } from "../../shared/storageKey.ts";

export type ControlStyle = "faders" | "knobs";

const CONTROL_STYLE_KEY = storageKey("controls");
export const CONTROL_STYLES: readonly ControlStyle[] = ["faders", "knobs"];

export const CONTROL_STYLE_LABEL: Record<ControlStyle, string> = { faders: "Faders", knobs: "Knobs" };

export function parseControlStyle(raw: string | null): ControlStyle {
  return raw === "knobs" ? "knobs" : "faders";
}

export function nextControlStyle(style: ControlStyle): ControlStyle {
  return style === "faders" ? "knobs" : "faders";
}

export function loadControlStyle(): ControlStyle {
  try {
    return parseControlStyle(localStorage.getItem(CONTROL_STYLE_KEY));
  } catch {
    return "faders";
  }
}

export function saveControlStyle(style: ControlStyle): void {
  try {
    if (style === "faders") localStorage.removeItem(CONTROL_STYLE_KEY);
    else localStorage.setItem(CONTROL_STYLE_KEY, style);
  } catch {
    // Storage can be blocked; the choice then lasts for this session only.
  }
}
