import assert from "node:assert/strict";
import { test } from "node:test";
import type { NoiseSuppression } from "@app/client";
import { initialState, applyCommand } from "../../mock/testCore.ts";
import { audioMock } from "../audio/mock.ts";
import { noiseMock } from "./mock.ts";
import { noiseAnnouncement, noiseStatus, noiseStrengthCommand, noiseStrengthText, noiseToggleCommand, noiseToggleTitle } from "./noiseLogic.ts";

const noise = (patch: Partial<NoiseSuppression>): NoiseSuppression => ({ enabled: false, strength: 0.7, state: "off", latencyMs: 0, misses: 0, ...patch });

test("the toggle flips the setting and leaves the strength alone", () => {
  assert.deepEqual(noiseToggleCommand(noise({})), { type: "setNoiseSuppression", enabled: true });
  assert.deepEqual(noiseToggleCommand(noise({ enabled: true })), { type: "setNoiseSuppression", enabled: false });
  assert.deepEqual(noiseStrengthCommand(0.25), { type: "setNoiseSuppression", strength: 0.25 });
  assert.equal(noiseAnnouncement(true), "Noise suppression on");
  assert.equal(noiseAnnouncement(false), "Noise suppression off");
  assert.match(noiseToggleTitle(noise({ enabled: true })), /Click to turn off/);
  assert.equal(noiseStrengthText(0.7), "70%");
});

test("the status shows nothing while off, then loading, the added latency or the failure", () => {
  assert.equal(noiseStatus(noise({ state: "active", latencyMs: 41 })), null);
  assert.deepEqual(noiseStatus(noise({ enabled: true, state: "loading" }))?.loading, true);
  assert.equal(noiseStatus(noise({ enabled: true, state: "loading" }))?.label, "Loading");
  const active = noiseStatus(noise({ enabled: true, state: "active", latencyMs: 41 }));
  assert.equal(active?.label, "+41 ms");
  assert.equal(active?.tone, "success");
  assert.doesNotMatch(active?.title ?? "", /uncleaned/);
  assert.match(noiseStatus(noise({ enabled: true, state: "active", latencyMs: 41, misses: 3 }))?.title ?? "", /3 frames/);
  const failed = noiseStatus(noise({ enabled: true, state: "failed" }));
  assert.equal(failed?.tone, "danger");
  assert.equal(failed?.loading, false);
});

test("the mock core turns it on and off and keeps the strength", () => {
  const s = initialState();
  assert.equal(s.noiseSuppression.enabled, false);
  assert.equal(applyCommand(s, { type: "setNoiseSuppression", enabled: true }).ok, true);
  assert.deepEqual([s.noiseSuppression.state, s.noiseSuppression.latencyMs], ["active", 41]);
  applyCommand(s, { type: "setNoiseSuppression", strength: 0.3 });
  assert.deepEqual([s.noiseSuppression.enabled, s.noiseSuppression.strength], [true, 0.3]);
  applyCommand(s, { type: "setNoiseSuppression", enabled: false });
  assert.deepEqual([s.noiseSuppression.state, s.noiseSuppression.latencyMs], ["off", 0]);
});

test("the mock core meters the mic after the suppressor only while it is on, below the raw level", () => {
  const s = initialState();
  assert.equal(noiseMock.meters?.(s, 1, 0).micProcessed, undefined);
  applyCommand(s, { type: "setNoiseSuppression", enabled: true });
  const processed = noiseMock.meters?.(s, 1, 0).micProcessed;
  const raw = audioMock.meters?.(s, 1, 0).channels?.mic;
  assert.ok(processed && raw && processed[0] < raw[0] && processed[1] < raw[1]);
});

test("the mock core refuses a strength out of range", () => {
  const s = initialState();
  assert.equal(applyCommand(s, { type: "setNoiseSuppression", strength: 2 }).ok, false);
  assert.equal(s.noiseSuppression.strength, 0.7);
});
