import { SILENCE_DB } from "@app/client";
import { wobble } from "../audio/mock.ts";
import { fail, ok, validVolume } from "../../mock/outcome.ts";
import type { MockFeature } from "../../mock/types.ts";

export const noiseMock: MockFeature = {
  initial: () => ({ noiseSuppression: { enabled: false, strength: 0.7, state: "off", latencyMs: 0, misses: 0 } }),
  apply(s, c) {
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
    if (!enabled) return {};
    const mic = Math.max(0, state.channels.findIndex((c) => c.kind === "mic"));
    const cut = 6 + 20 * strength;
    return { micProcessed: [Math.max(SILENCE_DB, wobble(t, mic, 40) - cut), Math.max(SILENCE_DB, wobble(t, mic + 0.4, 40) - cut)] };
  },
};
