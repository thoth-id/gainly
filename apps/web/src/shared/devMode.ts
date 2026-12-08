import type { State } from "@app/client";
import { storageKey } from "./storageKey.ts";

const DEV_MODE_KEY = storageKey("dev");

export function parseDevMode(raw: string | null): boolean {
  return raw === "1";
}

export function loadDevMode(): boolean {
  try {
    return parseDevMode(localStorage.getItem(DEV_MODE_KEY));
  } catch {
    return false;
  }
}

export function saveDevMode(on: boolean): void {
  try {
    if (on) localStorage.setItem(DEV_MODE_KEY, "1");
    else localStorage.removeItem(DEV_MODE_KEY);
  } catch {
    // Storage can be blocked; the choice then lasts for this session only.
  }
}

export function copiedText(id: string): string {
  return `Copied ${id}`;
}

export function apiBase(origin: string): string {
  return `${origin}/api/v1`;
}

export function stateJson(state: State): string {
  return JSON.stringify(state, null, 2);
}

export function diagnosticFacts(state: State, origin: string): [string, string][] {
  return [
    ["API", apiBase(origin)],
    ["Product", state.product],
    ["State revision", String(state.revision)],
    ["Sample rate", `${state.engine.sampleRate} Hz`],
    ["Engine running", state.engine.running ? "yes" : "no"],
    ["Driver installed", state.engine.driverInstalled ? "yes" : "no"],
  ];
}
