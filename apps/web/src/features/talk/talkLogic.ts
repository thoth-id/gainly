import { CAPTURE_LABEL, captureState } from "../../shared/captureLogic.ts";
import type { Command, MicStatus, MixId, Privacy, Talk } from "@app/client";

export type TalkStatus = "mutedSpeech" | "onAir" | "idle";

/** Speech that nobody hears is the warning to show; it cannot overlap a talk that opens the call. */
export function talkStatus(talk: Talk): TalkStatus {
  if (talk.mutedSpeech) return "mutedSpeech";
  return talk.active ? "onAir" : "idle";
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

export function isPushToTalk(talk: Talk, mix: MixId): boolean {
  return talk.pushToTalk.includes(mix);
}

export function pushToTalkCommand(talk: Talk, mix: MixId): Command {
  return { type: "setPushToTalk", mix, enabled: !isPushToTalk(talk, mix) };
}

export function pushToTalkAnnouncement(mixLabel: string, enabled: boolean): string {
  return enabled ? `Push to talk on in ${mixLabel}` : `Push to talk off in ${mixLabel}`;
}

export function pushToTalkTitle(mixLabel: string, enabled: boolean): string {
  return enabled
    ? `The mic is silent in ${mixLabel} unless a Talk key opens it. Click to turn off`
    : `Make the mic silent in ${mixLabel} until a Talk key opens it`;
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

export function talkToggleCommand(talk: Talk): Command | null {
  if (talk.active) return { type: "stopTalk" };
  if (talk.pushToTalk.length === 0) return null;
  return { type: "talk", open: [...talk.pushToTalk], close: [], latched: true };
}

export function talkToggleTitle(talk: Talk): string {
  if (talk.active) return "A talk is running. Click to stop it";
  if (talk.pushToTalk.length === 0) return "Turn on push-to-talk in a mix first: Talk opens the mic in those mixes";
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

export function micBadge(mic: MicStatus, talk: Talk): MicBadge {
  const status = talkStatus(talk);
  if (status === "mutedSpeech") return { label: talkBadge(status), tone: "danger", dot: true };
  if (status === "onAir") return { label: talkBadge(status), tone: "success", dot: true };
  const state = captureState(mic.enabled, mic.active);
  return { label: CAPTURE_LABEL[state], tone: state === "live" ? "success" : "neutral", dot: state === "live" };
}
