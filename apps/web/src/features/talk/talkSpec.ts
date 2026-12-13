import { MIX_IDS, visibleMixIds, visiblePushToTalkMixes, type Channel, type Command, type MixId, type State, type TalkSpec, type TalkTarget } from "@app/client";
import { isOnAir, isPushToTalk, onAirChannels } from "./talkLogic.ts";

export const TALK_HINT = "Hold to talk, tap to latch";

const micOf = (state: State): Channel | undefined => state.channels.find((c) => c.kind === "mic");

function channelTarget(channel: Channel): TalkTarget {
  return { channel: channel.id };
}

/** The `talk` command of a spec. The Mic is the default target, so it carries none. */
export function talkSpecCommand(state: State, spec: TalkSpec, latched: boolean): Command {
  const mic = micOf(state);
  const forMic = typeof spec.target === "object" && spec.target.channel === mic?.id;
  return forMic ? { type: "talk", open: spec.open, close: spec.close, latched } : { type: "talk", open: spec.open, close: spec.close, latched, target: spec.target };
}

export function cellSpec(channel: Channel, mix: MixId): TalkSpec {
  return { target: channelTarget(channel), open: [mix], close: [] };
}

/** The channel header: opens its visible push-to-talk mixes; null when it has none. */
export function rowSpec(state: State, channel: Channel): TalkSpec | null {
  const open = visiblePushToTalkMixes(state, channelTarget(channel));
  return open.length === 0 ? null : { target: channelTarget(channel), open, close: [] };
}

/** The mix column header: every push-to-talk send of the mix; null when no channel has one there. */
export function columnSpec(state: State, mix: MixId): TalkSpec | null {
  return state.channels.some((c) => isPushToTalk(c, mix)) ? { target: "allPushToTalk", open: [mix], close: [] } : null;
}

export function pushToTalkMixes(state: State): MixId[] {
  return visiblePushToTalkMixes(state, "allPushToTalk");
}

export function talkHint(...parts: string[]): string {
  return `${parts.join(" ")}. ${TALK_HINT}`;
}

export function cellLabel(channel: Channel, mixLabel: string): string {
  return channel.kind === "mic" ? `Talk in ${mixLabel}` : `Talk on ${channel.name} in ${mixLabel}`;
}

export function cellTitle(channel: Channel, mixLabel: string, onAir: boolean): string {
  return onAir ? `On air. ${TALK_HINT}` : `${cellLabel(channel, mixLabel)}. ${TALK_HINT}`;
}

export function rowTitle(channel: Channel, onAir: boolean): string {
  return onAir ? `On air. ${TALK_HINT}` : `Talk on ${channel.name} in its push-to-talk mixes. ${TALK_HINT}`;
}

export function columnTitle(mixLabel: string, onAir: boolean): string {
  return onAir ? `On air. ${TALK_HINT}` : `Talk on every push-to-talk send in ${mixLabel}. ${TALK_HINT}`;
}

export function rowOnAir(state: State, channel: Channel): boolean {
  const open = state.talk.active?.open ?? [];
  return isOnAir(state, channel.id) && open.some((mix) => isPushToTalk(channel, mix));
}

export function columnOnAir(state: State, mix: MixId): boolean {
  return state.talk.active?.open.includes(mix) === true && onAirChannels(state).some((c) => isPushToTalk(c, mix));
}

export type TalkMode = "pushToTalk" | "callOnly" | "streamOnly" | "cough" | "custom";

export const TALK_MODES: readonly TalkMode[] = ["pushToTalk", "callOnly", "streamOnly", "cough", "custom"];

export const TALK_MODE_LABEL: Record<TalkMode, string> = {
  pushToTalk: "Push to talk",
  callOnly: "Call only",
  streamOnly: "Stream only",
  cough: "Cough",
  custom: "Custom",
};

/** The mode of the sidebar Talk button and, for Custom, the mixes it opens and closes. */
export interface TalkPrefs {
  mode: TalkMode;
  open: MixId[];
  close: MixId[];
}

export const DEFAULT_TALK_PREFS: TalkPrefs = { mode: "pushToTalk", open: [], close: [] };

/** The sidebar Talk button. Push to talk is the global talk; the other modes act on the Mic, like the Stream Deck key modes. Null when it has nothing to open. */
export function modeSpec(state: State, prefs: TalkPrefs): TalkSpec | null {
  const mic = micOf(state);
  const target: TalkTarget = { channel: mic?.id ?? "mic" };
  switch (prefs.mode) {
    case "pushToTalk": {
      const open = pushToTalkMixes(state);
      return open.length === 0 ? null : { target: "allPushToTalk", open, close: [] };
    }
    case "callOnly":
      return { target, open: ["chat"], close: ["stream"] };
    case "streamOnly":
      return { target, open: ["stream"], close: ["chat"] };
    case "cough":
      return { target, open: [], close: visibleMixIds(state) };
    case "custom": {
      const open = MIX_IDS.filter((m) => prefs.open.includes(m));
      const close = MIX_IDS.filter((m) => prefs.close.includes(m));
      return open.length === 0 && close.length === 0 ? null : { target, open, close };
    }
  }
}

export function modeTitle(state: State, prefs: TalkPrefs): string {
  if (modeSpec(state, prefs) === null) {
    return prefs.mode === "custom" ? "Pick the mixes to open or close in the Talk menu" : "Turn on push-to-talk on a channel first: Talk opens the sends that have it";
  }
  switch (prefs.mode) {
    case "pushToTalk":
      return talkHint("Talk on every push-to-talk send");
    case "callOnly":
      return talkHint("Talk to the call only");
    case "streamOnly":
      return talkHint("Talk to the stream only");
    case "cough":
      return talkHint("Silence the mic in every mix");
    case "custom":
      return talkHint("Custom talk");
  }
}

/** A mix cannot be both opened and closed: choosing it in one list takes it out of the other. */
export function toggleCustomMix(prefs: TalkPrefs, list: "open" | "close", mix: MixId): TalkPrefs {
  const other = list === "open" ? "close" : "open";
  const has = prefs[list].includes(mix);
  return { ...prefs, [list]: has ? prefs[list].filter((m) => m !== mix) : [...prefs[list], mix], [other]: prefs[other].filter((m) => m !== mix) };
}

export function parseTalkPrefs(raw: string | null): TalkPrefs {
  if (raw === null) return DEFAULT_TALK_PREFS;
  try {
    const value: unknown = JSON.parse(raw);
    if (typeof value !== "object" || value === null) return DEFAULT_TALK_PREFS;
    const { mode, open, close } = value as Record<string, unknown>;
    const mixes = (list: unknown): MixId[] => (Array.isArray(list) ? MIX_IDS.filter((m) => list.includes(m)) : []);
    return { mode: TALK_MODES.find((m) => m === mode) ?? "pushToTalk", open: mixes(open), close: mixes(close) };
  } catch {
    return DEFAULT_TALK_PREFS;
  }
}
