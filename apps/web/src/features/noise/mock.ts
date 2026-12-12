import { SILENCE_DB } from "@app/client";
import { wobble } from "../audio/mock.ts";
import { effectiveGainDb } from "./micGainLogic.ts";
import { fail, ok, validVolume } from "../../mock/outcome.ts";
import type { MockFeature } from "../../mock/types.ts";

const LIMITER_CEILING_DB = -1;

export const noiseMock: MockFeature = {
  initial: () => ({ noiseSuppression: { enabled: true, strength: 0.25, state: "active", latencyMs: 41, misses: 0 } }),
  apply(s, c) {
    if (c.type === "setMicGain") {
      if (c.db !== undefined && (!Number.isFinite(c.db) || c.db < 0 || c.db > 20)) return fail("db out of range");
      if (c.db !== undefined) s.mic.gainDb = c.db;
      if (c.enabled !== undefined) s.mic.gainEnabled = c.enabled;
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
    const gain = effectiveGainDb(state.mic);
    if (!enabled && gain <= 0) return {};
    const mic = Math.max(0, state.channels.findIndex((c) => c.kind === "mic"));
    const denoised = (phase: number): number => wobble(t, mic + phase, 40) - (enabled ? 6 + 20 * strength : 0);
    const [left, right] = [denoised(0) + gain, denoised(0.4) + gain];
    const over = Math.max(0, Math.max(left, right) - LIMITER_CEILING_DB);
    const capped = (db: number): number => Math.max(SILENCE_DB, Math.min(db, LIMITER_CEILING_DB));
    return {
      ...(enabled && { micDenoised: [denoised(0), denoised(0.4)] as [number, number] }),
      micProcessed: [capped(left), capped(right)],
      micLimiterReductionDb: over,
    };
  },
};
