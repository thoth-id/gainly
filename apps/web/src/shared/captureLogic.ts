import type { CaptureReason, CaptureStatus, Channel, MicStatus, VideoReason, VideoState } from "@app/client";

export type CaptureState = "live" | "idle" | "off";

export const CAPTURE_LABEL: Record<CaptureState, string> = { live: "Live", idle: "Idle", off: "Off" };

export function captureState(enabled: boolean, active: boolean): CaptureState {
  if (!enabled) return "off";
  return active ? "live" : "idle";
}

const CAPTURE_REASON: Record<CaptureReason, string> = {
  chat: "an app uses Virtual Chat",
  stream: "an app uses Virtual Stream",
  personal: "Personal is on",
};

const VIDEO_REASON: Record<VideoReason, string> = {
  outputWindow: "the output window is open",
  preview: "the preview is open",
};

function list(items: readonly string[]): string {
  return items.length < 2 ? (items[0] ?? "") : `${items.slice(0, -1).join(", ")} and ${items[items.length - 1]}`;
}

const MIC_IDLE_HINT = "Opens when an app uses Virtual Chat or Virtual Stream, or when Personal is on";
const VIDEO_IDLE_HINT = "Starts when the output window is open or the preview is open";

export function micStatusTitle(mic: Pick<MicStatus, "enabled" | "active" | "reasons">): string {
  if (!mic.enabled) return "Switched off: the mic stays closed whatever the sends say";
  if (!mic.active) return `Closed. ${MIC_IDLE_HINT}`;
  if (mic.reasons.length === 0) return "Open for a moment longer, then closes";
  return `Open because ${list(mic.reasons.map((r) => CAPTURE_REASON[r]))}`;
}

type CaptureSource = "system" | "alerts" | "app";

const SOURCE_NAME: Record<CaptureSource, string> = { system: "System sound", alerts: "Alert sounds", app: "This app" };

const SOURCE_IDLE_HINT: Record<CaptureSource, string> = {
  system: "Reads System when an app plays to Virtual Output and a send can be heard",
  alerts: "Reads Alerts when macOS plays an alert sound and a send can be heard",
  app: "Reads this app when it plays sound and a send can be heard",
};

export function channelCaptureTitle(kind: Channel["kind"], capture: CaptureStatus): string {
  const key: CaptureSource = kind === "system" ? "system" : kind === "alerts" ? "alerts" : "app";
  if (!capture.active) return `Idle. ${SOURCE_IDLE_HINT[key]}`;
  if (capture.reasons.length === 0) return `${SOURCE_NAME[key]} is read for a moment longer, then stops`;
  return `${SOURCE_NAME[key]} is read because ${list(capture.reasons.map((r) => CAPTURE_REASON[r]))}`;
}

export function videoStatusTitle(video: Pick<VideoState, "enabled" | "active" | "reasons">): string {
  if (!video.enabled) return "Switched off: the camera and screen captures stay closed";
  if (!video.active) return `Stopped. ${VIDEO_IDLE_HINT}`;
  if (video.reasons.length === 0) return "Running for a moment longer, then stops";
  return `Running because ${list(video.reasons.map((r) => VIDEO_REASON[r]))}`;
}
