import type { Channel } from "@app/client";
import { iconRowSplit, type AppItem } from "./routing.ts";
import { plural } from "../../shared/format.ts";

/** App icons that fit on a channel row beside the "+K" note. */
const ROW_APP_ICONS = 4;

export function hiddenMixesLabel(count: number): string {
  if (count === 0) return "Hidden mixes";
  return plural(count, "hidden mix", "hidden mixes");
}

interface AppsRow {
  shown: AppItem[];
  caption: string;
}

export function appsRow(apps: readonly AppItem[], subtitle: string): AppsRow {
  if (apps.length === 0) return { shown: [], caption: "No apps" };
  const { shown, hidden } = iconRowSplit(apps.length, ROW_APP_ICONS);
  return { shown: apps.slice(0, shown), caption: hidden > 0 ? `+${hidden}` : subtitle };
}

interface SubtitleFacts {
  micDevice: string | null;
  sounds: number;
}

export function channelSubtitle(kind: Channel["kind"], facts: SubtitleFacts): string {
  switch (kind) {
    case "mic":
      return facts.micDevice ?? "No input";
    case "system":
      return "Everything else";
    case "alerts":
      return "macOS sounds";
    case "soundboard":
      return plural(facts.sounds, "sound");
    case "app":
      return "";
  }
}
