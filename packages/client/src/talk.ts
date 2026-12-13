import { MIX_IDS } from "./protocol.ts";
import type { MixId } from "./generated/MixId.ts";
import type { State } from "./generated/State.ts";
import type { Talk } from "./generated/Talk.ts";
import type { TalkTarget } from "./generated/TalkTarget.ts";

/** What one Talk button or key asks for: the channels it targets and the mixes it opens and closes. */
export interface TalkSpec {
  target: TalkTarget;
  open: MixId[];
  close: MixId[];
}

export function visibleMixIds(state: State): MixId[] {
  return state.mixes.filter((m) => !m.hidden).map((m) => m.id);
}

/** The visible mixes where the target has push-to-talk, in mix order; `allPushToTalk` takes every channel that has it. */
export function visiblePushToTalkMixes(state: State, target: TalkTarget): MixId[] {
  const channels = target === "allPushToTalk" ? state.channels : state.channels.filter((c) => c.id === target.channel);
  const visible = visibleMixIds(state);
  return MIX_IDS.filter((mix) => visible.includes(mix) && channels.some((c) => c.sends[mix].pushToTalk));
}

function sameMixes(a: readonly MixId[], b: readonly MixId[]): boolean {
  return a.length === b.length && a.every((m) => b.includes(m));
}

function sameTarget(a: TalkTarget, b: TalkTarget): boolean {
  if (typeof a === "string" || typeof b === "string") return a === b;
  return a.channel === b.channel;
}

/**
 * Specs are compared by what they ask for, not by the button or key: equal specs from different levels are
 * deliberately the same talk, because the core runs one talk at a time and cannot tell them apart.
 */
export function sameTalkSpec(a: TalkSpec, b: TalkSpec): boolean {
  return sameTarget(a.target, b.target) && sameMixes(a.open, b.open) && sameMixes(a.close, b.close);
}

/** The running talk is the spec's. */
export function talkSpecActive(talk: Talk, spec: TalkSpec): boolean {
  return talk.active !== null && sameTalkSpec(talk.active, spec);
}
