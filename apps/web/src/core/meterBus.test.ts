import assert from "node:assert/strict";
import { test } from "node:test";
import { pickLimiterReduction, pickMeter } from "./meterBus.ts";
import type { Meters } from "@app/client";

const silent: [number, number] = [-120, -120];
const meters: Meters = {
  channels: { mic: [-6, -8] },
  mixes: { personal: [-3, -3], chat: silent, stream: silent },
  sends: { mic: { personal: [-36, -38], chat: silent, stream: silent } },
  sounds: {},
  effects: {},
};

test("pickMeter reads input, mix and send levels", () => {
  assert.deepEqual(pickMeter(meters, { kind: "channel", id: "mic" }), [-6, -8]);
  assert.deepEqual(pickMeter(meters, { kind: "mix", id: "personal" }), [-3, -3]);
  assert.deepEqual(pickMeter(meters, { kind: "send", id: "mic", mix: "personal" }), [-36, -38]);
});

test("pickMeter reads the output peak of an effect, silent while the core sends none", () => {
  const withEffects: Meters = { ...meters, effects: { "mic-gain": { peak: [-30, -32], limiterReductionDb: 2.5 } } };
  assert.deepEqual(pickMeter(withEffects, { kind: "effect", id: "mic-gain" }), [-30, -32]);
  assert.deepEqual(pickMeter(withEffects, { kind: "effect", id: "ghost" }), silent);
  assert.deepEqual(pickMeter(meters, { kind: "effect", id: "mic-gain" }), silent);
});

test("pickLimiterReduction reads the reduction of one gain effect, zero when there is none", () => {
  const withEffects: Meters = { ...meters, effects: { a: { peak: silent, limiterReductionDb: 2.5 }, b: { peak: silent } } };
  assert.equal(pickLimiterReduction(withEffects, "a"), 2.5);
  assert.equal(pickLimiterReduction(withEffects, "b"), 0);
  assert.equal(pickLimiterReduction(meters, "a"), 0);
});

test("pickMeter reports silence for unknown channels and a core without sends", () => {
  assert.deepEqual(pickMeter(meters, { kind: "send", id: "ghost", mix: "chat" }), silent);
  assert.deepEqual(pickMeter({ channels: {}, mixes: meters.mixes, sounds: {}, effects: {} }, { kind: "send", id: "mic", mix: "chat" }), silent);
});
