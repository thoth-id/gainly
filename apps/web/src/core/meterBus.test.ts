import assert from "node:assert/strict";
import { test } from "node:test";
import { pickMeter } from "./meterBus.ts";
import type { Meters } from "@app/client";

const silent: [number, number] = [-120, -120];
const meters: Meters = {
  channels: { mic: [-6, -8] },
  mixes: { personal: [-3, -3], chat: silent, stream: silent },
  sends: { mic: { personal: [-36, -38], chat: silent, stream: silent } },
};

test("pickMeter reads input, mix and send levels", () => {
  assert.deepEqual(pickMeter(meters, { kind: "channel", id: "mic" }), [-6, -8]);
  assert.deepEqual(pickMeter(meters, { kind: "mix", id: "personal" }), [-3, -3]);
  assert.deepEqual(pickMeter(meters, { kind: "send", id: "mic", mix: "personal" }), [-36, -38]);
});

test("pickMeter reads the mic after noise suppression, silent while the core sends none", () => {
  assert.deepEqual(pickMeter({ ...meters, micProcessed: [-30, -32] }, { kind: "processed", id: "mic" }), [-30, -32]);
  assert.deepEqual(pickMeter(meters, { kind: "processed", id: "mic" }), silent);
});

test("pickMeter reads the mic right after noise suppression, silent while the core sends none", () => {
  assert.deepEqual(pickMeter({ ...meters, micDenoised: [-20, -22] }, { kind: "denoised", id: "mic" }), [-20, -22]);
  assert.deepEqual(pickMeter(meters, { kind: "denoised", id: "mic" }), silent);
});

test("pickMeter reports silence for unknown channels and a core without sends", () => {
  assert.deepEqual(pickMeter(meters, { kind: "send", id: "ghost", mix: "chat" }), silent);
  assert.deepEqual(pickMeter({ channels: {}, mixes: meters.mixes }, { kind: "send", id: "mic", mix: "chat" }), silent);
});
