import assert from "node:assert/strict";
import { test } from "node:test";
import { initialState, applyCommand } from "../../mock/testCore.ts";
import { audioMock } from "../audio/mock.ts";
import { pickLimiterReduction } from "../../core/meterBus.ts";
import type { Meters } from "@app/client";
import { noiseMock } from "./mock.ts";
import { clampMicGain, effectiveGainDb, gainFromUnit, gainToUnit, isLimiting, micGainAnnouncement, micGainCommand, micGainSwitchCommand, micGainSwitchTitle, micGainText, micGainTitle } from "./micGainLogic.ts";

test("the gain text shows the sign, one decimal and the unit", () => {
  assert.equal(micGainText(0), "+0.0 dB");
  assert.equal(micGainText(6), "+6.0 dB");
  assert.equal(micGainText(12.5), "+12.5 dB");
  assert.equal(micGainText(40), "+20.0 dB");
});

test("the command carries the gain kept inside 0 to 20", () => {
  assert.deepEqual(micGainCommand(6.5), { type: "setMicGain", db: 6.5 });
  assert.deepEqual(micGainCommand(-3), { type: "setMicGain", db: 0 });
  assert.deepEqual(micGainCommand(99), { type: "setMicGain", db: 20 });
  assert.equal(clampMicGain(Number.NaN), 0);
  assert.match(micGainTitle(0), /limiter/);
});

test("the switch command sends only the switch, so the value is kept", () => {
  assert.deepEqual(micGainSwitchCommand(false), { type: "setMicGain", enabled: false });
  assert.deepEqual(micGainSwitchCommand(true), { type: "setMicGain", enabled: true });
  assert.equal(micGainAnnouncement(false), "Mic gain off");
  assert.equal(micGainAnnouncement(true), "Mic gain on");
  assert.match(micGainSwitchTitle(true), /limiter stays on/);
  assert.match(micGainSwitchTitle(false), /0 dB/);
});

test("the gain is treated as 0 dB while it is off and keeps its value", () => {
  assert.equal(effectiveGainDb({ gainDb: 6, gainEnabled: true }), 6);
  assert.equal(effectiveGainDb({ gainDb: 6, gainEnabled: false }), 0);
});

test("the send controls drive the gain as a share of 0 to 20 dB in tenths", () => {
  assert.equal(gainFromUnit(0), 0);
  assert.equal(gainFromUnit(0.3), 6);
  assert.equal(gainFromUnit(0.37), 7.4);
  assert.equal(gainFromUnit(1), 20);
  assert.equal(gainFromUnit(2), 20);
  assert.equal(gainToUnit(5), 0.25);
  assert.equal(gainToUnit(40), 1);
});

test("the limiter counts as acting from a tenth of a dB", () => {
  assert.equal(isLimiting(0), false);
  assert.equal(isLimiting(0.05), false);
  assert.equal(isLimiting(3), true);
});

test("the limiter reduction reads zero while the core sends none", () => {
  const meters: Meters = { channels: {}, mixes: { personal: [-120, -120], chat: [-120, -120], stream: [-120, -120] } };
  assert.equal(pickLimiterReduction(meters), 0);
  assert.equal(pickLimiterReduction({ ...meters, micLimiterReductionDb: 4.5 }), 4.5);
});

test("the mock core sets the gain and the switch, keeps what is left out and refuses a gain out of range", () => {
  const s = initialState();
  assert.deepEqual([s.mic.gainDb, s.mic.gainEnabled], [6, true]);
  assert.equal(applyCommand(s, { type: "setMicGain", db: 8 }).ok, true);
  assert.equal(applyCommand(s, { type: "setMicGain", enabled: false }).ok, true);
  assert.deepEqual([s.mic.gainDb, s.mic.gainEnabled], [8, false]);
  assert.equal(applyCommand(s, { type: "setMicGain", db: 21, enabled: true }).ok, false);
  assert.equal(applyCommand(s, { type: "setMicGain", db: -1 }).ok, false);
  assert.deepEqual([s.mic.gainDb, s.mic.gainEnabled], [8, false]);
});

test("the mock core meters the mic after the gain, capped at the ceiling, and reports the limiter", () => {
  const s = initialState();
  applyCommand(s, { type: "setNoiseSuppression", enabled: false });
  applyCommand(s, { type: "setMicGain", db: 0 });
  assert.equal(noiseMock.meters?.(s, 1, 0).micProcessed, undefined);
  applyCommand(s, { type: "setMicGain", db: 20 });
  const loud = noiseMock.meters?.(s, 1, 0);
  assert.ok(loud?.micProcessed && loud.micProcessed.every((db) => db <= -1));
  const raw = audioMock.meters?.(s, 1, 0).channels?.mic;
  assert.ok(raw && loud.micProcessed[0] > raw[0]);
  assert.ok((loud.micLimiterReductionDb ?? -1) >= 0);
  let reduced = false;
  for (let t = 0; t < 30; t += 0.1) reduced ||= (noiseMock.meters?.(s, t, 0).micLimiterReductionDb ?? 0) > 0;
  assert.ok(reduced);
});

test("the mock core meters the gain stage above the suppressor stage, and nothing extra while the gain is off", () => {
  const s = initialState();
  const on = noiseMock.meters?.(s, 1, 0);
  assert.ok(on?.micDenoised && on.micProcessed && on.micProcessed[0] > on.micDenoised[0]);
  applyCommand(s, { type: "setMicGain", enabled: false });
  const off = noiseMock.meters?.(s, 1, 0);
  assert.ok(off?.micDenoised && off.micProcessed && off.micProcessed[0] === off.micDenoised[0]);
  applyCommand(s, { type: "setNoiseSuppression", enabled: false });
  assert.deepEqual(noiseMock.meters?.(s, 1, 0), {});
});
