import { CAPTURE_LABEL, captureState } from "../../shared/captureLogic.ts";
import type { ReactNode } from "react";
import type { MenuItem } from "../../shared/ui/Menu.tsx";
import { MIX_IDS, type Channel, type Command, type MicStatus, type Mix, type MixId, type Privacy, type State, type Talk } from "@app/client";

export type TalkStatus = "mutedSpeech" | "onAir" | "idle";

/** Speech that nobody hears is the warning to show; it cannot overlap a talk that opens the call. A talk that does not reach the Mic is not the Mic's "on air". */
export function talkStatus(talk: Talk, micOnAir: boolean): TalkStatus {
  if (talk.mutedSpeech) return "mutedSpeech";
  return talk.active && micOnAir ? "onAir" : "idle";
}

const micOf = (state: State): Channel | undefined => state.channels.find((c) => c.kind === "mic");

export function hasPushToTalk(channel: Channel): boolean {
  return MIX_IDS.some((mix) => channel.sends[mix].pushToTalk);
}

/** The channels the running talk reaches, "allPushToTalk" resolved each time like the core does: the Mic plus every channel with push-to-talk in a mix. */
export function onAirChannels(state: State): Channel[] {
  const target = state.talk.active?.target;
  if (!target) return [];
  if (target === "allPushToTalk") return state.channels.filter((c) => c.kind === "mic" || hasPushToTalk(c));
  return state.channels.filter((c) => c.id === target.channel);
}

export function isOnAir(state: State, channelId: string): boolean {
  return onAirChannels(state).some((c) => c.id === channelId);
}

/** The channels other than the Mic that a running talk reaches, for the status region. */
export function onAirAnnouncement(state: State): string {
  const others = onAirChannels(state).filter((c) => c.kind !== "mic");
  return others.length === 0 ? "" : `On air: ${others.map((c) => c.name).join(", ")}`;
}

export function talkBadge(status: TalkStatus): string {
  switch (status) {
    case "mutedSpeech":
      return "You're muted";
    case "onAir":
      return "On air";
    case "idle":
      return "";
  }
}

export function talkBadgeTitle(status: TalkStatus): string {
  switch (status) {
    case "mutedSpeech":
      return "The mic hears you, but your call is silent. Hold your Talk key or turn off push-to-talk";
    case "onAir":
      return "A talk is running: the mic plays in the mixes it opens";
    case "idle":
      return "";
  }
}

/** The mixes where the Mic send is push-to-talk. */
export function micPushToTalkMixes(state: State): MixId[] {
  const mic = micOf(state);
  return mic ? MIX_IDS.filter((mix) => mic.sends[mix].pushToTalk) : [];
}

export function isPushToTalk(channel: Channel, mix: MixId): boolean {
  return channel.sends[mix].pushToTalk;
}

/** The Mic is the default channel of the command, so it carries none. */
export function pushToTalkCommand(channel: Channel, mix: MixId, enabled: boolean = !isPushToTalk(channel, mix)): Command {
  return channel.kind === "mic" ? { type: "setPushToTalk", mix, enabled } : { type: "setPushToTalk", mix, enabled, channel: channel.id };
}

/** A talk that reaches the channel and opens the mix is what the cell's icon shows as on air. */
export function pushToTalkOnAir(state: State, channelId: string, mix: MixId): boolean {
  return isOnAir(state, channelId) && state.talk.active?.open.includes(mix) === true;
}

interface SendActions {
  onPushToTalk: (mix: MixId, enabled: boolean) => void;
  onMute: (mix: MixId, muted: boolean) => void;
}

interface SendMenuHandlers extends SendActions {
  label: (mix: MixId) => string;
  mark: (mix: Mix) => ReactNode;
}

/** The two checkable items of one send: Push to talk and Mute. */
export function sendItems(channel: Channel, mix: MixId, actions: SendActions): MenuItem[] {
  return [
    { label: "Push to talk", icon: "mic", checked: isPushToTalk(channel, mix), onSelect: () => actions.onPushToTalk(mix, !isPushToTalk(channel, mix)) },
    { label: "Mute", icon: "volume_off", checked: channel.sends[mix].muted, onSelect: () => actions.onMute(mix, !channel.sends[mix].muted) },
  ];
}

/** The per-mix part of a channel menu: for each visible mix a heading with the items of that send. */
export function sendMenuItems(channel: Channel, mixes: readonly Mix[], handlers: SendMenuHandlers): MenuItem[] {
  return mixes.filter((m) => !m.hidden).flatMap((m): MenuItem[] => [{ kind: "heading", label: handlers.label(m.id), mark: handlers.mark(m) }, ...sendItems(channel, m.id, handlers)]);
}

/** The cell icon turns push-to-talk off, so its name says the state and the action. */
export function pushToTalkIconLabel(channel: Channel, mixLabel: string, onAir: boolean): string {
  return `${pushToTalkLabel(channel, mixLabel)}, ${onAir ? "on air" : "on"}. Turn off`;
}

export function pushToTalkIconTitle(channel: Channel, mixLabel: string, onAir: boolean): string {
  return onAir ? `On air in ${mixLabel}. Click to turn push to talk off` : pushToTalkTitle(channel, mixLabel, true);
}

export function pushToTalkLabel(channel: Channel, mixLabel: string): string {
  return channel.kind === "mic" ? `Push to talk in ${mixLabel}` : `Push to talk for ${channel.name} in ${mixLabel}`;
}

export function pushToTalkAnnouncement(channel: Channel, mixLabel: string, enabled: boolean): string {
  const subject = channel.kind === "mic" ? "" : ` for ${channel.name}`;
  return enabled ? `Push to talk${subject} on in ${mixLabel}` : `Push to talk${subject} off in ${mixLabel}`;
}

export function pushToTalkTitle(channel: Channel, mixLabel: string, enabled: boolean): string {
  const subject = channel.kind === "mic" ? "The mic" : channel.name;
  return enabled
    ? `${subject} is silent in ${mixLabel} unless a Talk key opens it. Click to turn off`
    : `Make ${channel.kind === "mic" ? "the mic" : channel.name} silent in ${mixLabel} until a Talk key opens it`;
}

export function privacyCommand(privacy: Privacy): Command {
  return { type: "setPrivacy", enabled: !privacy.enabled };
}

export function privacyTitle(privacy: Privacy): string {
  return privacy.enabled ? "Privacy is on: scene switched and mic muted in every mix. Click to restore" : "Privacy: switch scene and mute the mic in every mix";
}

export function privacyAnnouncement(privacy: Privacy): string {
  return privacy.enabled ? "Privacy off" : "Privacy on";
}

export function talkToggleCommand(state: State): Command | null {
  if (state.talk.active) return { type: "stopTalk" };
  const mixes = micPushToTalkMixes(state);
  if (mixes.length === 0) return null;
  return { type: "talk", open: mixes, close: [], latched: true };
}

export function talkToggleTitle(state: State): string {
  if (state.talk.active) return "A talk is running. Click to stop it";
  if (micPushToTalkMixes(state).length === 0) return "Turn on push-to-talk in a mix first: Talk opens the mic in those mixes";
  return "Open the mic in the push-to-talk mixes until you stop the talk";
}

export function talkToggleAnnouncement(talk: Talk): string {
  return talk.active ? "Talk off" : "Talk on";
}

export type BadgeTone = "neutral" | "success" | "warning" | "danger" | "info";

interface MicBadge {
  label: string;
  tone: BadgeTone;
  dot: boolean;
}

export function micBadge(mic: MicStatus, talk: Talk, micOnAir: boolean): MicBadge {
  const status = talkStatus(talk, micOnAir);
  if (status === "mutedSpeech") return { label: talkBadge(status), tone: "danger", dot: true };
  if (status === "onAir") return { label: talkBadge(status), tone: "success", dot: true };
  const state = captureState(mic.enabled, mic.active);
  return { label: CAPTURE_LABEL[state], tone: state === "live" ? "success" : "neutral", dot: state === "live" };
}
