import type { Command, Meters, State } from "@app/client";
import { SILENCE_DB } from "@app/client";
import { PRODUCT_NAME } from "../generated/brand.ts";
import { fail, type Outcome } from "./outcome.ts";
import type { MockFeature } from "./types.ts";

interface FakeCore {
  initialState: () => State;
  /** Mutates `state` in place; the caller bumps the revision on success. */
  applyCommand: (state: State, command: Command, now?: number) => Outcome;
  tick: (state: State, now: number) => boolean;
  meters: (state: State, t: number, now: number) => Meters;
}

export function createFakeCore(features: readonly MockFeature[]): FakeCore {
  const settle = (state: State): void => features.forEach((f) => f.settle?.(state));
  return {
    initialState() {
      // Each feature fills its own part of the state, so the type cannot see that all of it is there.
      const state = Object.assign({ revision: 1, product: PRODUCT_NAME }, ...features.map((f) => f.initial?.())) as State;
      settle(state);
      return state;
    },
    applyCommand(state, command, now = 0) {
      for (const feature of features) {
        const outcome = feature.apply?.(state, command, now);
        if (!outcome) continue;
        if (outcome.ok) settle(state);
        return outcome;
      }
      return fail(`unhandled command: ${command.type}`);
    },
    tick: (state, now) => features.reduce((changed, f) => (f.tick?.(state, now) ?? false) || changed, false),
    meters(state, t, now) {
      const silent: [number, number] = [SILENCE_DB, SILENCE_DB];
      const meters: Meters = { channels: {}, mixes: { personal: silent, chat: silent, stream: silent }, sends: {}, sounds: {}, effects: {} };
      return Object.assign(meters, ...features.map((f) => f.meters?.(state, t, now)));
    },
  };
}
