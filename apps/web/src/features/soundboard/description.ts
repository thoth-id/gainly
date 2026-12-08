import type { State } from "@app/client";
import { plural } from "../../shared/format.ts";

export function soundboardDescription(state: State): string {
  return `${plural(state.sounds.length, "sound")}. Click a pad to play.`;
}
