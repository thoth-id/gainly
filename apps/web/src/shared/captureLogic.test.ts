import assert from "node:assert/strict";
import { test } from "node:test";
import { captureState, channelCaptureTitle, micStatusTitle, videoStatusTitle } from "./captureLogic.ts";

test("the switch wins over what is running", () => {
  assert.equal(captureState(false, true), "off");
  assert.equal(captureState(true, true), "live");
  assert.equal(captureState(true, false), "idle");
});

test("the mic title says why it is open or closed", () => {
  assert.match(micStatusTitle({ enabled: false, active: false, reasons: [] }), /^Switched off/);
  assert.match(micStatusTitle({ enabled: true, active: false, reasons: [] }), /Virtual Chat or Virtual Stream, or when Personal is on/);
  assert.equal(micStatusTitle({ enabled: true, active: true, reasons: ["chat", "personal"] }), "Open because an app uses Virtual Chat and Personal is on");
  assert.match(micStatusTitle({ enabled: true, active: true, reasons: [] }), /moment longer/);
});

test("the video title says why it runs", () => {
  assert.equal(videoStatusTitle({ enabled: true, active: true, reasons: ["outputWindow", "preview"] }), "Running because the output window is open and the preview is open");
  assert.match(videoStatusTitle({ enabled: true, active: false, reasons: [] }), /^Stopped/);
  assert.match(videoStatusTitle({ enabled: false, active: false, reasons: [] }), /^Switched off/);
});

test("the System and app titles say why the source is read", () => {
  assert.match(channelCaptureTitle("system", { active: false, reasons: [] }), /^Idle\. Reads System when an app plays to Virtual Output/);
  assert.match(channelCaptureTitle("alerts", { active: false, reasons: [] }), /^Idle\. Reads Alerts when macOS plays an alert sound/);
  assert.match(channelCaptureTitle("app", { active: false, reasons: [] }), /^Idle\. Reads this app when it plays sound/);
  assert.equal(channelCaptureTitle("app", { active: true, reasons: ["personal"] }), "This app is read because Personal is on");
  assert.equal(
    channelCaptureTitle("system", { active: true, reasons: ["chat", "stream"] }),
    "System sound is read because an app uses Virtual Chat and an app uses Virtual Stream",
  );
  assert.match(channelCaptureTitle("app", { active: true, reasons: [] }), /moment longer/);
});
