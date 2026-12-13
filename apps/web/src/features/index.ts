import { audio } from "./audio/index.ts";
import { devices } from "./devices/index.ts";
import { discord } from "./discord/index.ts";
import { effects } from "./effects/index.ts";
import { flow } from "./flow/index.ts";
import { nowplaying } from "./nowplaying/index.ts";
import { buildRegistry, type ViewIdOf } from "./registry.ts";
import { settings } from "./settings/index.ts";
import { soundboard } from "./soundboard/index.ts";
import { talk } from "./talk/index.ts";
import { video } from "./video/index.ts";
import { shortcutAttr as attrOf } from "../shared/shortcuts.ts";

const FEATURES = [audio, flow, soundboard, video, devices, nowplaying, discord, talk, effects, settings] as const;

type Feature = (typeof FEATURES)[number];
type ShortcutIdOf<F> = F extends { readonly shortcuts: readonly (infer S)[] } ? (S extends { readonly id: infer I extends string } ? I : never) : never;

export type ViewId = ViewIdOf<Feature>;
export type ShortcutId = `show:${ViewId}` | ShortcutIdOf<Feature>;

export const registry = buildRegistry(FEATURES);

export function shortcutAttr(id: ShortcutId): string {
  const def = registry.shortcuts.find((d) => d.id === id);
  return def ? attrOf(def) : "";
}

export function shortcutKeys(id: ShortcutId): string | undefined {
  return registry.shortcuts.find((d) => d.id === id)?.keys.join("+");
}
