import assert from "node:assert/strict";
import { test } from "node:test";
import type { State } from "./generated/State.ts";
import { sameTalkSpec, talkSpecActive, visibleMixIds, visiblePushToTalkMixes } from "./talk.ts";

const send = (pushToTalk: boolean) => ({ volume: 1, muted: false, pushToTalk });
const channel = (id: string, ptt: [boolean, boolean, boolean]) => ({ id, sends: { personal: send(ptt[0]), chat: send(ptt[1]), stream: send(ptt[2]) } });
const mix = (id: string, hidden = false) => ({ id, hidden });

function state(hiddenStream = false): State {
  return {
    channels: [channel("mic", [false, true, false]), channel("music", [false, false, true]), channel("other", [false, false, false])],
    mixes: [mix("personal"), mix("chat"), mix("stream", hiddenStream)],
    talk: { active: null, mutedSpeech: false },
  } as unknown as State;
}

test("the push-to-talk mixes of a target are the visible ones where it has it", () => {
  assert.deepEqual(visiblePushToTalkMixes(state(), { channel: "mic" }), ["chat"]);
  assert.deepEqual(visiblePushToTalkMixes(state(), { channel: "music" }), ["stream"]);
  assert.deepEqual(visiblePushToTalkMixes(state(), { channel: "other" }), []);
  assert.deepEqual(visiblePushToTalkMixes(state(), { channel: "gone" }), []);
  assert.deepEqual(visiblePushToTalkMixes(state(), "allPushToTalk"), ["chat", "stream"]);
  assert.deepEqual(visiblePushToTalkMixes(state(true), "allPushToTalk"), ["chat"]);
  assert.deepEqual(visiblePushToTalkMixes(state(true), { channel: "music" }), []);
  assert.deepEqual(visibleMixIds(state(true)), ["personal", "chat"]);
});

test("specs are equal by target and mixes, whatever their order", () => {
  const spec = { target: "allPushToTalk" as const, open: ["chat" as const, "stream" as const], close: [] };
  assert.equal(sameTalkSpec(spec, { ...spec, open: ["stream", "chat"] }), true);
  assert.equal(sameTalkSpec(spec, { ...spec, target: { channel: "mic" } }), false);
  assert.equal(sameTalkSpec({ ...spec, target: { channel: "a" } }, { ...spec, target: { channel: "a" } }), true);
  assert.equal(sameTalkSpec(spec, { ...spec, close: ["personal"] }), false);
});

test("a spec is active when the running talk has its target and mixes", () => {
  const spec = { target: { channel: "mic" }, open: ["chat" as const], close: [] };
  const talk = { active: { ...spec, latched: false }, mutedSpeech: false };
  assert.equal(talkSpecActive(talk, spec), true);
  assert.equal(talkSpecActive({ active: null, mutedSpeech: false }, spec), false);
  assert.equal(talkSpecActive(talk, { ...spec, open: ["stream"] }), false);
});
