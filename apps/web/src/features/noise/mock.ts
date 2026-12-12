import { SILENCE_DB } from "@app/client";
import { wobble } from "../audio/mock.ts";
import { fail, ok, validVolume } from "../../mock/outcome.ts";
import type { MockFeature } from "../../mock/types.ts";

const LIMITER_CEILING_DB = -1;

export const noiseMock: MockFeature = {
  initial: () => ({ noiseSuppression: { enabled: false, strength: 0.7, state: "off", latencyMs: 0, misses: 0 } }),
  apply(s, c) {
    if (c.type === "setMicGain") {
      if (!Number.isFinite(c.db) || c.db < 0 || c.db > 20) return fail("db out of range");
      s.mic.gainDb = c.db;
      return ok;
    }
    if (c.type !== "setNoiseSuppression") return null;
    if (c.strength !== undefined && !validVolume(c.strength)) return fail("strength out of range");
    if (c.enabled !== undefined) s.noiseSuppression.enabled = c.enabled;
    if (c.strength !== undefined) s.noiseSuppression.strength = c.strength;
    s.noiseSuppression.state = s.noiseSuppression.enabled ? "active" : "off";
    s.noiseSuppression.latencyMs = s.noiseSuppression.enabled ? 41 : 0;
    return ok;
  },
  meters(state, t) {
    const { enabled, strength } = state.noiseSuppression;
    const gain = state.mic.gainDb;
    if (!enabled && gain <= 0) return {};
    const mic = Math.max(0, state.channels.findIndex((c) => c.kind === "mic"));
    const level = (phase: number): number => wobble(t, mic + phase, 40) - (enabled ? 6 + 20 * strength : 0) + gain;
    const [left, right] = [level(0), level(0.4)];
    const over = Math.max(0, Math.max(left, right) - LIMITER_CEILING_DB);
    return {
      micProcessed: [Math.max(SILENCE_DB, Math.min(left, LIMITER_CEILING_DB)), Math.max(SILENCE_DB, Math.min(right, LIMITER_CEILING_DB))],
      micLimiterReductionDb: over,
    };
  },
};
