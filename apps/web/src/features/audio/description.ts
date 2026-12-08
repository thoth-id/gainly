import type { State } from "@app/client";
import { plural } from "../../shared/format.ts";

export function audioDescription(state: State): string {
  return `${plural(state.channels.length, "channel")} into ${plural(state.mixes.filter((m) => !m.hidden).length, "mix", "mixes")}. Each cell is one send.`;
}
