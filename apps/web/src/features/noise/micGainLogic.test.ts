import assert from "node:assert/strict";
import { test } from "node:test";
import { initialState, applyCommand } from "../../mock/testCore.ts";
import { audioMock } from "../audio/mock.ts";
import { pickLimiterReduction } from "../../core/meterBus.ts";
import type { Meters } from "@app/client";
import { noiseMock } from "./mock.ts";
import { clampMicGain, isLimiting, micGainCommand, micGainText, micGainTitle, micProcessed } from "./micGainLogic.ts";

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

test("the limiter counts as acting from a tenth of a dB, and the second meter shows with the suppressor or a gain", () => {
  assert.equal(isLimiting(0), false);
  assert.equal(isLimiting(0.05), false);
  assert.equal(isLimiting(3), true);
  assert.equal(micProcessed(false, 0), false);
  assert.equal(micProcessed(true, 0), true);
  assert.equal(micProcessed(false, 0.5), true);
});

test("the limiter reduction reads zero while the core sends none", () => {
  const meters: Meters = { channels: {}, mixes: { personal: [-120, -120], chat: [-120, -120], stream: [-120, -120] } };
  assert.equal(pickLimiterReduction(meters), 0);
  assert.equal(pickLimiterReduction({ ...meters, micLimiterReductionDb: 4.5 }), 4.5);
});

test("the mock core sets the gain and refuses one out of range", () => {
  const s = initialState();
  assert.equal(s.mic.gainDb, 0);
  assert.equal(applyCommand(s, { type: "setMicGain", db: 8 }).ok, true);
  assert.equal(s.mic.gainDb, 8);
  assert.equal(applyCommand(s, { type: "setMicGain", db: 21 }).ok, false);
  assert.equal(applyCommand(s, { type: "setMicGain", db: -1 }).ok, false);
  assert.equal(s.mic.gainDb, 8);
});

test("the mock core meters the mic after the gain, capped at the ceiling, and reports the limiter", () => {
  const s = initialState();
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
