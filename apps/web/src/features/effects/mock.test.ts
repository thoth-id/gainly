import assert from "node:assert/strict";
import { test } from "node:test";
import type { Command, Effect, State } from "@app/client";
import { applyCommand, initialState, tick } from "../../mock/testCore.ts";

const chain = (state: State, id: string): Effect[] => state.channels.find((c) => c.id === id)?.effects ?? [];
const run = (state: State, command: Command) => applyCommand(state, command, 1000);

test("addEffect puts a new effect with a core id and default params at the index or the end", () => {
  const state = initialState();
  assert.deepEqual(run(state, { type: "addEffect", channel: "app-1", kind: "gain" }), { ok: true });
  assert.deepEqual(run(state, { type: "addEffect", channel: "app-1", kind: "noiseSuppression", index: 0 }), { ok: true });
  const [first, second] = chain(state, "app-1");
  assert.equal(first?.kind, "noiseSuppression");
  assert.deepEqual(first?.params, { strength: 0.7 });
  assert.deepEqual(first?.status, { state: "loading", latencyMs: 0, misses: 0 });
  assert.deepEqual(second?.params, { db: 0 });
  assert.equal(second?.status, undefined);
  assert.notEqual(first?.id, second?.id);
});

test("a new noise suppression effect turns active once the model has loaded", () => {
  const state = initialState();
  run(state, { type: "addEffect", channel: "app-1", kind: "noiseSuppression" });
  assert.equal(chain(state, "app-1")[0]?.status?.state, "loading");
  assert.equal(tick(state, 1100), false);
  assert.equal(tick(state, 5000), true);
  assert.deepEqual(chain(state, "app-1")[0]?.status, { state: "active", latencyMs: 50, misses: 0 });
});

test("the limits are 4 effects per chain and 3 noise suppression effects in all", () => {
  const state = initialState();
  assert.deepEqual(run(state, { type: "addEffect", channel: "app-1", kind: "noiseSuppression" }), { ok: true });
  assert.deepEqual(run(state, { type: "addEffect", channel: "system", kind: "noiseSuppression" }), { ok: false, error: "too many noise suppression effects (limit 3)" });
  const app = state.channels.find((c) => c.id === "app-1")!;
  app.effects = [1, 2, 3, 4].map((n) => ({ id: `g${n}`, kind: "gain", enabled: true, params: { db: 0 } }));
  assert.deepEqual(run(state, { type: "addEffect", channel: "app-1", kind: "noiseSuppression" }), { ok: false, error: "too many effects on the channel (limit 4)" });
  assert.deepEqual(run(state, { type: "addEffect", channel: "nope", kind: "gain" }), { ok: false, error: "unknown channel: nope" });
  assert.deepEqual(run(state, { type: "addEffect", channel: "system", kind: "gain", index: 1 }), { ok: false, error: "index is out of range" });
});

test("removeEffect and setEffect find the effect on any channel", () => {
  const state = initialState();
  assert.deepEqual(run(state, { type: "setEffect", effect: "voice-noise-suppression", enabled: false, params: { strength: 0.2 } }), { ok: true });
  const voice = chain(state, "app-3")[0];
  assert.equal(voice?.enabled, false);
  assert.deepEqual(voice?.params, { strength: 0.2 });
  assert.equal(voice?.status?.state, "off");
  assert.deepEqual(run(state, { type: "setEffect", effect: "voice-noise-suppression", params: { db: 3 } }), { ok: false, error: "params do not match the kind of the effect" });
  assert.deepEqual(run(state, { type: "setEffect", effect: "music-gain", params: { db: 21 } }), { ok: false, error: "db is out of range" });
  assert.deepEqual(run(state, { type: "setEffect", effect: "nope", enabled: true }), { ok: false, error: "unknown effect: nope" });
  assert.deepEqual(run(state, { type: "removeEffect", effect: "music-gain" }), { ok: true });
  assert.deepEqual(chain(state, "app-2"), []);
  assert.deepEqual(run(state, { type: "removeEffect", effect: "music-gain" }), { ok: false, error: "unknown effect: music-gain" });
});

test("moveEffect keeps the id inside a chain and across channels, and mirrors the core's limits", () => {
  const state = initialState();
  assert.deepEqual(run(state, { type: "moveEffect", effect: "mic-gain", index: 0 }), { ok: true });
  assert.deepEqual(chain(state, "mic").map((e) => e.id), ["mic-gain", "mic-noise-suppression"]);
  assert.deepEqual(run(state, { type: "moveEffect", effect: "mic-gain", index: 2 }), { ok: false, error: "index is out of range" });
  assert.deepEqual(run(state, { type: "moveEffect", effect: "mic-gain", channel: "app-3", index: 1 }), { ok: true });
  assert.deepEqual(chain(state, "app-3").map((e) => e.id), ["voice-noise-suppression", "mic-gain"]);
  assert.deepEqual(chain(state, "mic").map((e) => e.id), ["mic-noise-suppression"]);
  assert.deepEqual(run(state, { type: "moveEffect", effect: "mic-gain", channel: "app-3", index: 3 }), { ok: false, error: "index is out of range" });
  assert.deepEqual(run(state, { type: "moveEffect", effect: "mic-gain", channel: "nope", index: 0 }), { ok: false, error: "unknown channel: nope" });
});

test("a full target chain refuses a moved effect", () => {
  const state = initialState();
  state.channels.find((c) => c.id === "app-1")!.effects = [1, 2, 3, 4].map((n) => ({ id: `g${n}`, kind: "gain", enabled: true, params: { db: 0 } }));
  assert.deepEqual(run(state, { type: "moveEffect", effect: "mic-noise-suppression", channel: "app-1", index: 0 }), { ok: false, error: "too many effects on the channel (limit 4)" });
});

test("a channel holds one effect of each kind, for add and for move", () => {
  const state = initialState();
  assert.deepEqual(run(state, { type: "addEffect", channel: "mic", kind: "gain" }), { ok: false, error: "the channel already has an effect of this kind" });
  assert.deepEqual(run(state, { type: "addEffect", channel: "app-2", kind: "gain" }), { ok: false, error: "the channel already has an effect of this kind" });
  assert.deepEqual(run(state, { type: "moveEffect", effect: "mic-gain", channel: "app-2", index: 0 }), { ok: false, error: "the channel already has an effect of this kind" });
  assert.deepEqual(chain(state, "mic").map((e) => e.id), ["mic-noise-suppression", "mic-gain"]);
  assert.deepEqual(run(state, { type: "moveEffect", effect: "mic-gain", index: 0 }), { ok: true });
  assert.deepEqual(run(state, { type: "addEffect", channel: "app-2", kind: "noiseSuppression" }), { ok: true });
});

test("setNoiseSuppression acts on the first noise suppression effect of the Mic and adds one at the start when missing", () => {
  const state = initialState();
  assert.deepEqual(run(state, { type: "setNoiseSuppression", enabled: false, strength: 0.3 }), { ok: true });
  const first = chain(state, "mic")[0];
  assert.deepEqual([first?.id, first?.enabled, first?.params], ["mic-noise-suppression", false, { strength: 0.3 }]);
  run(state, { type: "removeEffect", effect: "mic-noise-suppression" });
  assert.deepEqual(run(state, { type: "setNoiseSuppression", enabled: false }), { ok: true });
  assert.deepEqual(chain(state, "mic").map((e) => e.kind), ["gain"]);
  assert.deepEqual(run(state, { type: "setNoiseSuppression", enabled: true }), { ok: true });
  assert.deepEqual(chain(state, "mic").map((e) => e.kind), ["noiseSuppression", "gain"]);
  assert.deepEqual(run(state, { type: "setNoiseSuppression", strength: 2 }), { ok: false, error: "strength is out of range" });
});

test("setMicGain acts on the first gain effect of the Mic and adds one at the end when missing", () => {
  const state = initialState();
  assert.deepEqual(run(state, { type: "setMicGain", db: 12, enabled: false }), { ok: true });
  assert.deepEqual([chain(state, "mic")[1]?.enabled, chain(state, "mic")[1]?.params], [false, { db: 12 }]);
  run(state, { type: "removeEffect", effect: "mic-gain" });
  assert.deepEqual(run(state, { type: "setMicGain", db: 4 }), { ok: true });
  const added = chain(state, "mic");
  assert.deepEqual(added.map((e) => e.kind), ["noiseSuppression", "gain"]);
  assert.deepEqual([added[1]?.enabled, added[1]?.params], [false, { db: 4 }]);
  assert.deepEqual(run(state, { type: "setMicGain", db: -1 }), { ok: false, error: "db is out of range" });
});

test("an alias does nothing without a Mic channel", () => {
  const state = initialState();
  state.channels = state.channels.filter((c) => c.id !== "mic");
  const before = JSON.stringify(state.channels);
  assert.deepEqual(run(state, { type: "setMicGain", db: 6 }), { ok: true });
  assert.equal(JSON.stringify(state.channels), before);
});

test("an alias that adds to a full Mic chain is refused", () => {
  const state = initialState();
  run(state, { type: "removeEffect", effect: "mic-noise-suppression" });
  state.channels.find((c) => c.id === "mic")!.effects = [1, 2, 3, 4].map((n) => ({ id: `g${n}`, kind: "gain", enabled: true, params: { db: 0 } }));
  assert.deepEqual(run(state, { type: "setNoiseSuppression", enabled: true }), { ok: false, error: "too many effects on the channel (limit 4)" });
});
