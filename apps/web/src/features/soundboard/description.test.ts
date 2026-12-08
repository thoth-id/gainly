import assert from "node:assert/strict";
import { test } from "node:test";
import { initialState } from "../../mock/testCore.ts";
import { soundboardDescription } from "./description.ts";

test("the Soundboard description counts sounds", () => {
  const state = initialState();
  assert.equal(soundboardDescription(state), `${state.sounds.length} sounds. Click a pad to play.`);
  assert.equal(soundboardDescription({ ...state, sounds: state.sounds.slice(0, 1) }), "1 sound. Click a pad to play.");
});
