import type { Command, MediaPause, SkippedMedia } from "@app/client";

export function mediaToggleCommand(media: MediaPause): Command {
  return media.paused.length === 0 ? { type: "pauseMedia" } : { type: "resumeMedia" };
}

export function mediaIsPaused(media: MediaPause): boolean {
  return media.paused.length > 0;
}

export function mediaLabel(media: MediaPause): string {
  return mediaIsPaused(media) ? "Resume media" : "Pause media";
}

export function pauseAllLabel(media: MediaPause): string {
  return mediaIsPaused(media) ? "Resume all" : "Pause all";
}

export function mediaAnnouncement(media: MediaPause): string {
  return mediaIsPaused(media) ? "Resumed media" : "Paused media";
}

const SAFARI_STYLE = new Set(["com.apple.Safari", "com.apple.SafariTechnologyPreview", "com.kagi.kagimacOS"]);

/** The menu that turns on "Allow JavaScript from Apple Events" in each browser. */
export function javascriptMenu(bundleId: string): string {
  return SAFARI_STYLE.has(bundleId) ? "Develop" : "View > Developer";
}

export function mediaHints(skipped: readonly SkippedMedia[]): string[] {
  const hints: string[] = [];
  for (const app of skipped) {
    if (app.reason === "javascriptOff") {
      hints.push(`To pause ${app.name}, turn on ${javascriptMenu(app.bundleId)} > Allow JavaScript from Apple Events in its menu bar.`);
    } else if (app.reason === "notAllowed") {
      hints.push(`To pause ${app.name}, allow it under System Settings > Privacy & Security > Automation.`);
    }
  }
  return hints;
}
