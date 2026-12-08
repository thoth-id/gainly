import assert from "node:assert/strict";
import { test } from "node:test";
import { javascriptMenu, mediaAnnouncement, mediaHints, mediaLabel, mediaToggleCommand, pauseAllLabel } from "./mediaLogic.ts";
import type { MediaPause } from "@app/client";

const idle: MediaPause = { paused: [], skipped: [] };
const paused: MediaPause = { paused: [{ bundleId: "com.spotify.client", name: "Spotify", how: "paused" }], skipped: [] };

test("the button pauses when nothing is paused and resumes otherwise", () => {
  assert.deepEqual(mediaToggleCommand(idle), { type: "pauseMedia" });
  assert.deepEqual(mediaToggleCommand(paused), { type: "resumeMedia" });
  assert.equal(mediaLabel(idle), "Pause media");
  assert.equal(mediaLabel(paused), "Resume media");
  assert.equal(pauseAllLabel(idle), "Pause all");
  assert.equal(pauseAllLabel(paused), "Resume all");
  assert.equal(mediaAnnouncement(idle), "Paused media");
  assert.equal(mediaAnnouncement(paused), "Resumed media");
});

test("browsers name the menu that turns scripts on", () => {
  assert.equal(javascriptMenu("com.apple.Safari"), "Develop");
  assert.equal(javascriptMenu("com.kagi.kagimacOS"), "Develop");
  assert.equal(javascriptMenu("com.google.Chrome"), "View > Developer");
  assert.equal(javascriptMenu("com.brave.Browser"), "View > Developer");
});

test("only skips the user can fix get a hint", () => {
  const hints = mediaHints([
    { bundleId: "com.google.Chrome", name: "Google Chrome", reason: "javascriptOff" },
    { bundleId: "com.apple.Safari", name: "Safari", reason: "javascriptOff" },
    { bundleId: "com.spotify.client", name: "Spotify", reason: "notAllowed" },
    { bundleId: "org.mozilla.firefox", name: "Firefox", reason: "notRouted" },
    { bundleId: "com.apple.Music", name: "Music", reason: "failed" },
  ]);
  assert.deepEqual(hints, [
    "To pause Google Chrome, turn on View > Developer > Allow JavaScript from Apple Events in its menu bar.",
    "To pause Safari, turn on Develop > Allow JavaScript from Apple Events in its menu bar.",
    "To pause Spotify, allow it under System Settings > Privacy & Security > Automation.",
  ]);
});
