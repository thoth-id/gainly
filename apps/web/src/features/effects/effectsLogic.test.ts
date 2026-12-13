import assert from "node:assert/strict";
import { test } from "node:test";
import type { Channel, Effect } from "@app/client";
import { initialState } from "../../mock/testCore.ts";
import {
  addHint,
  addItemLabel,
  addProblem,
  controlLabel,
  controlTitle,
  dropMark,
  gainFromUnit,
  gainToUnit,
  isLimiting,
  levelTitle,
  moveProblem,
  noiseStatus,
  nudgeIndex,
  paramCommand,
  paramText,
  paramUnit,
  planDrop,
  reasonText,
  EFFECT_KIND_TAKEN,
  TOO_MANY_EFFECTS,
  TOO_MANY_NOISE_SUPPRESSION,
  voiceWarning,
} from "./effectsLogic.ts";

const channel = (id: string): Channel => {
  const found = initialState().channels.find((c) => c.id === id);
  assert.ok(found);
  return found;
};

const noise = (id: string): Effect => ({ id, kind: "noiseSuppression", enabled: true, params: { strength: 0.5 } });
const gain = (id: string): Effect => ({ id, kind: "gain", enabled: true, params: { db: 3 } });

test("the sample state has the chains of ADR-0042", () => {
  const state = initialState();
  assert.deepEqual(channel("mic").effects.map((e) => e.kind), ["noiseSuppression", "gain"]);
  assert.deepEqual(channel("app-3").effects.map((e) => e.kind), ["noiseSuppression"]);
  assert.deepEqual(channel("app-2").effects.map((e) => e.kind), ["gain"]);
  assert.deepEqual(state.channels.filter((c) => c.effects.length === 0).map((c) => c.id), ["system", "alerts", "soundboard", "app-1"]);
});

test("a chain holds 4 effects and 3 noise suppression effects exist in all", () => {
  const { channels } = initialState();
  assert.equal(addProblem(channels, "app-1", "noiseSuppression"), null);
  const full = channels.map((c) => (c.id === "app-1" ? { ...c, effects: [gain("a"), gain("b"), gain("c"), gain("d")] } : c));
  assert.equal(addProblem(full, "app-1", "noiseSuppression"), TOO_MANY_EFFECTS);
  const many = channels.map((c) => (c.id === "app-1" ? { ...c, effects: [noise("n3")] } : c));
  assert.equal(addProblem(many, "system", "noiseSuppression"), TOO_MANY_NOISE_SUPPRESSION);
  assert.equal(addProblem(many, "system", "gain"), null);
  assert.equal(addProblem(channels, "ghost", "gain"), "unknown channel: ghost");
});

test("a channel takes one effect of each kind", () => {
  const { channels } = initialState();
  assert.equal(addProblem(channels, "mic", "gain"), EFFECT_KIND_TAKEN);
  assert.equal(addProblem(channels, "mic", "noiseSuppression"), EFFECT_KIND_TAKEN);
  assert.equal(addProblem(channels, "app-2", "gain"), EFFECT_KIND_TAKEN);
  assert.equal(addProblem(channels, "app-2", "noiseSuppression"), null);
  assert.equal(addHint(EFFECT_KIND_TAKEN), "Already added");
  assert.equal(reasonText(EFFECT_KIND_TAKEN), "The channel already has an effect of this kind");
  assert.equal(moveProblem(channels, "mic-gain", "app-2", 0), EFFECT_KIND_TAKEN);
  assert.equal(moveProblem(channels, "mic-gain", "app-3", 0), null);
  assert.equal(moveProblem(channels, "mic-gain", "mic", 0), null);
  assert.deepEqual(planDrop(channels, { type: "palette", kind: "gain" }, { channel: "mic", slot: 0 }), { ok: false, reason: "The channel already has an effect of this kind" });
  assert.deepEqual(planDrop(channels, { type: "chip", effect: "mic-gain" }, { channel: "app-2", slot: 0 }), { ok: false, reason: "The channel already has an effect of this kind" });
});

test("the menu hint says why an item is off", () => {
  assert.equal(addHint(TOO_MANY_EFFECTS), "Chain full");
  assert.equal(addHint(TOO_MANY_NOISE_SUPPRESSION), "Limit 3");
  assert.equal(reasonText(TOO_MANY_EFFECTS), "Too many effects on the channel (limit 4)");
});

test("a move inside a chain needs an index in it, to another channel one up to its end and room", () => {
  const { channels } = initialState();
  assert.equal(moveProblem(channels, "mic-gain", "mic", 0), null);
  assert.equal(moveProblem(channels, "mic-gain", "mic", 2), "index is out of range");
  assert.equal(moveProblem(channels, "mic-gain", "app-1", 0), null);
  assert.equal(moveProblem(channels, "mic-gain", "app-1", 1), "index is out of range");
  assert.equal(moveProblem(channels, "ghost", "app-1", 0), "unknown effect: ghost");
  const full = channels.map((c) => (c.id === "app-1" ? { ...c, effects: [gain("a"), gain("b"), gain("c"), gain("d")] } : c));
  assert.equal(moveProblem(full, "mic-noise-suppression", "app-1", 4), TOO_MANY_EFFECTS);
});

test("dropping a palette item adds it at the slot", () => {
  const { channels } = initialState();
  const plan = planDrop(channels, { type: "palette", kind: "gain" }, { channel: "app-1", slot: 0 });
  assert.deepEqual(plan, { ok: true, command: { type: "addEffect", channel: "app-1", kind: "gain", index: 0 }, announcement: "Gain added to Browser, position 1" });
  assert.deepEqual(planDrop(channels, { type: "palette", kind: "noiseSuppression" }, { channel: "app-2", slot: 9 }), {
    ok: true,
    command: { type: "addEffect", channel: "app-2", kind: "noiseSuppression", index: 1 },
    announcement: "Noise suppression added to Music, position 2",
  });
});

test("a drop that breaks a limit is refused with the core's reason", () => {
  const channels = initialState().channels.map((c) => (c.id === "app-1" ? { ...c, effects: [noise("n3"), gain("a"), gain("b"), gain("c")] } : c));
  assert.deepEqual(planDrop(channels, { type: "palette", kind: "noiseSuppression" }, { channel: "app-1", slot: 0 }), { ok: false, reason: "The channel already has an effect of this kind" });
  assert.deepEqual(planDrop(channels, { type: "palette", kind: "noiseSuppression" }, { channel: "system", slot: 0 }), { ok: false, reason: "Too many noise suppression effects (limit 3)" });
  const full = initialState().channels.map((c) => (c.id === "app-1" ? { ...c, effects: [gain("a"), gain("b"), gain("c"), gain("d")] } : c));
  assert.deepEqual(planDrop(full, { type: "chip", effect: "mic-noise-suppression" }, { channel: "app-1", slot: 0 }), { ok: false, reason: "Too many effects on the channel (limit 4)" });
});

test("a chip moves inside its chain by the slot it is dropped on", () => {
  const { channels } = initialState();
  assert.equal(planDrop(channels, { type: "chip", effect: "mic-noise-suppression" }, { channel: "mic", slot: 0 }).ok, "none");
  assert.equal(planDrop(channels, { type: "chip", effect: "mic-noise-suppression" }, { channel: "mic", slot: 1 }).ok, "none");
  const plan = planDrop(channels, { type: "chip", effect: "mic-noise-suppression" }, { channel: "mic", slot: 2 });
  assert.deepEqual(plan, { ok: true, command: { type: "moveEffect", effect: "mic-noise-suppression", index: 1 }, announcement: "Noise suppression moved to Mic, position 2" });
  assert.deepEqual(planDrop(channels, { type: "chip", effect: "mic-gain" }, { channel: "mic", slot: 0 }), {
    ok: true,
    command: { type: "moveEffect", effect: "mic-gain", index: 0 },
    announcement: "Gain moved to Mic, position 1",
  });
});

test("a chip dropped on another channel moves there", () => {
  const { channels } = initialState();
  assert.deepEqual(planDrop(channels, { type: "chip", effect: "mic-gain" }, { channel: "app-3", slot: 0 }), {
    ok: true,
    command: { type: "moveEffect", effect: "mic-gain", channel: "app-3", index: 0 },
    announcement: "Gain moved to Voice, position 1",
  });
  assert.equal(planDrop(channels, { type: "chip", effect: "ghost" }, { channel: "app-3", slot: 0 }).ok, false);
});

test("the drop line goes before the row the drop lands on, or after the last row", () => {
  assert.equal(dropMark(null, 0, 2), undefined);
  assert.equal(dropMark(0, 0, 2), "before");
  assert.equal(dropMark(1, 1, 2), "before");
  assert.equal(dropMark(1, 0, 2), undefined);
  assert.equal(dropMark(2, 1, 2), "after");
  assert.equal(dropMark(2, 0, 2), undefined);
});

test("labels name the effect and the channel", () => {
  assert.equal(addItemLabel("noiseSuppression"), "Add noise suppression");
  assert.equal(addItemLabel("gain"), "Add gain");
  assert.equal(controlLabel(noise("n"), "Mic"), "Noise suppression strength on Mic");
  assert.equal(controlLabel(gain("g"), "Mic"), "Gain on Mic");
  assert.match(controlTitle({ ...noise("n"), enabled: false }, "Mic"), /Turn noise suppression on/);
  assert.equal(levelTitle(gain("g"), "Mic"), "Mic level after gain");
});

test("the keyboard nudges a chip one place and stops at the ends", () => {
  assert.equal(nudgeIndex(0, 3, -1), null);
  assert.equal(nudgeIndex(1, 3, -1), 0);
  assert.equal(nudgeIndex(1, 3, 1), 2);
  assert.equal(nudgeIndex(2, 3, 1), null);
});

test("the controls run 0 to 1 and map to strength and gain", () => {
  assert.equal(gainFromUnit(0.5), 10);
  assert.equal(gainFromUnit(2), 20);
  assert.equal(gainFromUnit(0.333), 6.7);
  assert.equal(gainToUnit(5), 0.25);
  assert.equal(gainToUnit(Number.NaN), 0);
  assert.equal(paramUnit({ strength: 0.7 }), 0.7);
  assert.equal(paramUnit({ db: 10 }), 0.5);
  assert.equal(paramText({ strength: 0.7 }), "70%");
  assert.equal(paramText({ db: 6 }), "+6.0 dB");
  assert.deepEqual(paramCommand(noise("n"), 0.456), { type: "setEffect", effect: "n", params: { strength: 0.46 } });
  assert.deepEqual(paramCommand(gain("g"), 0.25), { type: "setEffect", effect: "g", params: { db: 5 } });
});

test("noise suppression reports its status only while on", () => {
  const effect: Effect = { ...noise("n"), status: { state: "active", latencyMs: 50, misses: 3 } };
  assert.deepEqual(noiseStatus(effect), { tone: "success", label: "+50 ms", title: "This channel reaches every mix 50 ms later. 3 frames played uncleaned because the computer was busy", loading: false });
  assert.equal(noiseStatus({ ...effect, status: { state: "loading", latencyMs: 0, misses: 0 } })?.loading, true);
  assert.equal(noiseStatus({ ...effect, status: { state: "failed", latencyMs: 0, misses: 0 } })?.tone, "danger");
  assert.equal(noiseStatus({ ...effect, enabled: false }), null);
  assert.equal(noiseStatus(noise("n")), null);
  assert.equal(noiseStatus({ ...gain("g"), status: { state: "active", latencyMs: 50, misses: 0 } }), null);
});

test("the limiter counts as acting from 0.1 dB", () => {
  assert.equal(isLimiting(0.05), false);
  assert.equal(isLimiting(0.1), true);
});

test("noise suppression on a channel that likely carries music says it is for voice", () => {
  assert.equal(voiceWarning(channel("mic"), "noiseSuppression"), null);
  assert.equal(voiceWarning(channel("app-3"), "noiseSuppression"), null);
  assert.match(voiceWarning(channel("app-2"), "noiseSuppression") ?? "", /voice/);
  assert.match(voiceWarning(channel("soundboard"), "noiseSuppression") ?? "", /mono/);
  assert.equal(voiceWarning(channel("app-2"), "gain"), null);
});
