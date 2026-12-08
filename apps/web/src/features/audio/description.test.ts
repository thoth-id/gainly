import assert from "node:assert/strict";
import { test } from "node:test";
import { initialState } from "../../mock/testCore.ts";
import { audioDescription } from "./description.ts";

test("the Audio description counts channels and visible mixes", () => {
  const state = initialState();
  const visible = state.mixes.filter((m) => !m.hidden).length;
  assert.equal(audioDescription(state), `${state.channels.length} channels into ${visible} mixes. Each cell is one send.`);
  const one = { ...state, channels: state.channels.slice(0, 1), mixes: state.mixes.slice(0, 1).map((m) => ({ ...m, hidden: false })) };
  assert.equal(audioDescription(one), "1 channel into 1 mix. Each cell is one send.");
});
