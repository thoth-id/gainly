import { SILENCE_DB, type Effect, type EffectKind, type EffectMeters, type EffectParams, type State } from "@app/client";
import { wobble } from "../audio/mock.ts";
import { fail, ok, type Outcome } from "../../mock/outcome.ts";
import type { MockFeature } from "../../mock/types.ts";
import { addProblem, findEffect, MAX_GAIN_DB, moveProblem } from "./effectsLogic.ts";

const LIMITER_CEILING_DB = -1;
const NOISE_LATENCY_MS = 50;
const NOISE_LOAD_MS = 900;
const DEFAULT_NOISE_STRENGTH = 0.7;
const MIC_CHANNEL_ID = "mic";

// When a noise suppression effect that is loading becomes active.
const readyAt = new Map<string, number>();

function newEffect(kind: EffectKind, now: number): Effect {
  const id = crypto.randomUUID().replaceAll("-", "");
  if (kind === "gain") return { id, kind, enabled: true, params: { db: 0 } };
  readyAt.set(id, now + NOISE_LOAD_MS);
  return { id, kind, enabled: true, params: { strength: DEFAULT_NOISE_STRENGTH }, status: { state: "loading", latencyMs: 0, misses: 0 } };
}

function validParams(params: EffectParams): boolean {
  if ("db" in params) return Number.isFinite(params.db) && params.db >= 0 && params.db <= MAX_GAIN_DB;
  return Number.isFinite(params.strength) && params.strength >= 0 && params.strength <= 1;
}

function paramName(params: EffectParams): string {
  return "db" in params ? "db" : "strength";
}

function startLoading(effect: Effect, now: number): void {
  if (effect.kind !== "noiseSuppression") return;
  readyAt.set(effect.id, now + NOISE_LOAD_MS);
  effect.status = { state: "loading", latencyMs: 0, misses: 0 };
}

function setEnabled(effect: Effect, enabled: boolean, now: number): void {
  if (effect.enabled === enabled) return;
  effect.enabled = enabled;
  if (effect.kind !== "noiseSuppression") return;
  if (enabled) startLoading(effect, now);
  else effect.status = { state: "off", latencyMs: 0, misses: 0 };
}

function setMicEffect(s: State, kind: EffectKind, enabled: boolean | undefined, params: EffectParams | undefined, now: number): Outcome {
  const mic = s.channels.find((c) => c.id === MIC_CHANNEL_ID);
  if (!mic) return ok;
  if (params && !validParams(params)) return fail(`${paramName(params)} is out of range`);
  let effect = mic.effects.find((e) => e.kind === kind);
  if (!effect) {
    if (enabled === false && !params) return ok;
    const problem = addProblem(s.channels, mic.id, kind);
    if (problem) return fail(problem);
    effect = newEffect(kind, now);
    mic.effects.splice(kind === "noiseSuppression" ? 0 : mic.effects.length, 0, effect);
    setEnabled(effect, enabled ?? false, now);
  } else if (enabled !== undefined) {
    setEnabled(effect, enabled, now);
  }
  if (params) effect.params = params;
  return ok;
}

export const effectsMock: MockFeature = {
  apply(s, c, now) {
    switch (c.type) {
      case "addEffect": {
        const channel = s.channels.find((ch) => ch.id === c.channel);
        if (!channel) return fail(`unknown channel: ${c.channel}`);
        const index = c.index ?? channel.effects.length;
        if (!Number.isInteger(index) || index < 0 || index > channel.effects.length) return fail("index is out of range");
        const problem = addProblem(s.channels, channel.id, c.kind);
        if (problem) return fail(problem);
        channel.effects.splice(index, 0, newEffect(c.kind, now));
        return ok;
      }
      case "removeEffect": {
        const found = findEffect(s.channels, c.effect);
        if (!found) return fail(`unknown effect: ${c.effect}`);
        found.channel.effects.splice(found.index, 1);
        readyAt.delete(c.effect);
        return ok;
      }
      case "moveEffect": {
        const found = findEffect(s.channels, c.effect);
        if (!found) return fail(`unknown effect: ${c.effect}`);
        const target = s.channels.find((ch) => ch.id === (c.channel ?? found.channel.id));
        if (!target) return fail(`unknown channel: ${c.channel}`);
        const problem = moveProblem(s.channels, c.effect, target.id, c.index);
        if (problem) return fail(problem);
        found.channel.effects.splice(found.index, 1);
        target.effects.splice(c.index, 0, found.effect);
        return ok;
      }
      case "setEffect": {
        const found = findEffect(s.channels, c.effect);
        if (!found) return fail(`unknown effect: ${c.effect}`);
        const { effect } = found;
        if (c.params) {
          if (!validParams(c.params)) return fail(`${paramName(c.params)} is out of range`);
          if (("db" in c.params ? "gain" : "noiseSuppression") !== effect.kind) return fail("params do not match the kind of the effect");
          effect.params = c.params;
        }
        if (c.enabled !== undefined) setEnabled(effect, c.enabled, now);
        return ok;
      }
      case "setNoiseSuppression":
        return setMicEffect(s, "noiseSuppression", c.enabled, c.strength === undefined ? undefined : { strength: c.strength }, now);
      case "setMicGain":
        return setMicEffect(s, "gain", c.enabled, c.db === undefined ? undefined : { db: c.db }, now);
      default:
        return null;
    }
  },
  tick(s, now) {
    let changed = false;
    for (const effect of s.channels.flatMap((c) => c.effects)) {
      if (effect.status?.state !== "loading" || now < (readyAt.get(effect.id) ?? 0)) continue;
      effect.status = { state: "active", latencyMs: NOISE_LATENCY_MS, misses: 0 };
      changed = true;
    }
    return changed;
  },
  meters(state, t) {
    const effects: Record<string, EffectMeters> = {};
    state.channels.forEach((channel, i) => {
      // A burst now and then, like a shout, so the limiter has something to do.
      const burst = (t + i * 1.7) % 6 < 0.7 ? 14 : 0;
      let level: [number, number] = [wobble(t, i, 40) + burst, wobble(t, i + 0.4, 40) + burst];
      for (const effect of channel.effects) {
        if (effect.kind === "noiseSuppression" && "strength" in effect.params) {
          const drop = effect.enabled ? 6 + 14 * effect.params.strength : 0;
          level = [level[0] - drop, level[1] - drop];
          effects[effect.id] = { peak: [Math.max(SILENCE_DB, level[0]), Math.max(SILENCE_DB, level[1])] };
        } else if ("db" in effect.params) {
          const lifted: [number, number] = effect.enabled ? [level[0] + effect.params.db, level[1] + effect.params.db] : level;
          const over = Math.max(0, Math.max(lifted[0], lifted[1]) - LIMITER_CEILING_DB);
          level = [Math.min(lifted[0], LIMITER_CEILING_DB), Math.min(lifted[1], LIMITER_CEILING_DB)];
          effects[effect.id] = { peak: [Math.max(SILENCE_DB, level[0]), Math.max(SILENCE_DB, level[1])], limiterReductionDb: over };
        }
      }
    });
    return { effects };
  },
};
