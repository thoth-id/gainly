import assert from "node:assert/strict";
import { test } from "node:test";
import { sameTalkSpec, talkSpecActive, type Channel, type MixId, type State, type Talk } from "@app/client";
import { initialState } from "../../mock/testCore.ts";
import {
  cellLabel,
  cellSpec,
  cellTitle,
  columnOnAir,
  columnSpec,
  DEFAULT_TALK_PREFS,
  modeSpec,
  parseTalkPrefs,
  pushToTalkMixes,
  modeTitle,
  rowOnAir,
  rowSpec,
  talkSpecCommand,
  toggleCustomMix,
} from "./talkSpec.ts";

const channelOf = (s: State, id: string): Channel => s.channels.find((c) => c.id === id)!;

/** The Mic in Chat and Music in Stream have push-to-talk. */
function withPushToTalk(): State {
  const s = initialState();
  channelOf(s, "mic").sends.chat.pushToTalk = true;
  channelOf(s, "app-2").sends.stream.pushToTalk = true;
  return s;
}

const running = (s: State, active: NonNullable<Talk["active"]>): State => ({ ...s, talk: { ...s.talk, active } });

test("each level builds the talk of its own channels and mixes", () => {
  const s = withPushToTalk();
  const mic = channelOf(s, "mic");
  const music = channelOf(s, "app-2");
  assert.deepEqual(talkSpecCommand(s, cellSpec(mic, "chat"), false), { type: "talk", open: ["chat"], close: [], latched: false });
  assert.deepEqual(talkSpecCommand(s, cellSpec(music, "stream"), true), { type: "talk", open: ["stream"], close: [], latched: true, target: { channel: "app-2" } });
  assert.deepEqual(rowSpec(s, music), { target: { channel: "app-2" }, open: ["stream"], close: [] });
  assert.equal(rowSpec(s, channelOf(s, "app-1")), null);
  assert.deepEqual(columnSpec(s, "chat"), { target: "allPushToTalk", open: ["chat"], close: [] });
  assert.equal(columnSpec(s, "personal"), null);
  assert.deepEqual(talkSpecCommand(s, columnSpec(s, "stream")!, false), { type: "talk", open: ["stream"], close: [], latched: false, target: "allPushToTalk" });
});

test("a channel row needs push-to-talk in a visible mix", () => {
  const s = withPushToTalk();
  s.mixes = s.mixes.map((m) => (m.id === "stream" ? { ...m, hidden: true } : m));
  assert.equal(rowSpec(s, channelOf(s, "app-2")), null);
  assert.deepEqual(rowSpec(s, channelOf(s, "mic"))?.open, ["chat"]);
});

test("the global talk opens the union of the push-to-talk mixes of every channel", () => {
  const s = withPushToTalk();
  assert.deepEqual(pushToTalkMixes(s), ["chat", "stream"]);
  assert.deepEqual(modeSpec(s, DEFAULT_TALK_PREFS), { target: "allPushToTalk", open: ["chat", "stream"], close: [] });
  assert.equal(modeSpec(initialState(), DEFAULT_TALK_PREFS), null);
});

test("rows and the global talk open only visible mixes", () => {
  const s = withPushToTalk();
  channelOf(s, "app-2").sends.chat.pushToTalk = true;
  s.mixes = s.mixes.map((m) => (m.id === "stream" ? { ...m, hidden: true } : m));
  assert.deepEqual(rowSpec(s, channelOf(s, "app-2"))?.open, ["chat"]);
  assert.deepEqual(pushToTalkMixes(s), ["chat"]);
  assert.deepEqual(modeSpec(s, DEFAULT_TALK_PREFS)?.open, ["chat"]);
});

test("the custom mode with nothing chosen has no talk and says what to do", () => {
  const s = initialState();
  const empty = { mode: "custom" as const, open: [] as MixId[], close: [] as MixId[] };
  assert.equal(modeSpec(s, empty), null);
  assert.match(modeTitle(s, empty), /Pick the mixes/);
  assert.notEqual(modeSpec(s, { ...empty, close: ["chat"] }), null);
});

test("equal specs from different levels are the same talk", () => {
  const s = withPushToTalk();
  const mic = channelOf(s, "mic");
  assert.equal(sameTalkSpec(cellSpec(mic, "chat"), rowSpec(s, mic)!), true);
  assert.equal(sameTalkSpec(cellSpec(mic, "chat"), cellSpec(mic, "stream")), false);
  assert.equal(sameTalkSpec(columnSpec(s, "chat")!, cellSpec(mic, "chat")), false);
});

test("the other modes act on the Mic like the Stream Deck key modes", () => {
  const s = initialState();
  const mic = { channel: "mic" };
  assert.deepEqual(modeSpec(s, { ...DEFAULT_TALK_PREFS, mode: "callOnly" }), { target: mic, open: ["chat"], close: ["stream"] });
  assert.deepEqual(modeSpec(s, { ...DEFAULT_TALK_PREFS, mode: "streamOnly" }), { target: mic, open: ["stream"], close: ["chat"] });
  assert.deepEqual(modeSpec(s, { ...DEFAULT_TALK_PREFS, mode: "cough" }), { target: mic, open: [], close: ["personal", "chat", "stream"] });
  s.mixes = s.mixes.map((m) => (m.id === "personal" ? { ...m, hidden: true } : m));
  assert.deepEqual(modeSpec(s, { ...DEFAULT_TALK_PREFS, mode: "cough" })?.close, ["chat", "stream"]);
  assert.deepEqual(modeSpec(s, { mode: "custom", open: ["stream", "personal"], close: ["chat"] }), { target: mic, open: ["personal", "stream"], close: ["chat"] });
  assert.deepEqual(talkSpecCommand(s, modeSpec(s, { ...DEFAULT_TALK_PREFS, mode: "callOnly" })!, true), { type: "talk", open: ["chat"], close: ["stream"], latched: true });
});

test("the custom mode keeps a mix in one list only", () => {
  const prefs = { mode: "custom" as const, open: ["chat"] as MixId[], close: [] as MixId[] };
  assert.deepEqual(toggleCustomMix(prefs, "close", "chat"), { mode: "custom", open: [], close: ["chat"] });
  assert.deepEqual(toggleCustomMix(prefs, "open", "chat"), { mode: "custom", open: [], close: [] });
  assert.deepEqual(toggleCustomMix(prefs, "open", "stream").open, ["chat", "stream"]);
});

test("the stored prefs fall back to push to talk when unreadable", () => {
  assert.deepEqual(parseTalkPrefs(null), DEFAULT_TALK_PREFS);
  assert.deepEqual(parseTalkPrefs("nope"), DEFAULT_TALK_PREFS);
  assert.deepEqual(parseTalkPrefs('{"mode":"bad"}'), DEFAULT_TALK_PREFS);
  assert.deepEqual(parseTalkPrefs('{"mode":"custom","open":["stream","x"],"close":["chat"]}'), { mode: "custom", open: ["stream"], close: ["chat"] });
});

test("a button is lit by the running talk: its own for the global one, any that reaches it for the others", () => {
  const s = withPushToTalk();
  const mic = channelOf(s, "mic");
  const music = channelOf(s, "app-2");
  const all = running(s, { open: ["chat", "stream"], close: [], latched: true, target: "allPushToTalk" });
  assert.equal(talkSpecActive(all.talk, modeSpec(s, DEFAULT_TALK_PREFS)!), true);
  assert.equal(talkSpecActive(all.talk, cellSpec(mic, "chat")), false);
  assert.equal(rowOnAir(all, mic), true);
  assert.equal(rowOnAir(all, music), true);
  assert.equal(columnOnAir(all, "chat"), true);
  assert.equal(columnOnAir(all, "personal"), false);

  const one = running(s, { open: ["stream"], close: [], latched: false, target: { channel: "app-2" } });
  assert.equal(talkSpecActive(one.talk, cellSpec(music, "stream")), true);
  assert.equal(rowOnAir(one, music), true);
  assert.equal(rowOnAir(one, mic), false);
  assert.equal(columnOnAir(one, "stream"), true);
  assert.equal(columnOnAir(one, "chat"), false);
  assert.equal(talkSpecActive(s.talk, cellSpec(mic, "chat")), false);
});

test("the cell texts name the channel and say how to use the button", () => {
  const s = initialState();
  assert.equal(cellLabel(channelOf(s, "mic"), "Chat"), "Talk in Chat");
  assert.equal(cellLabel(channelOf(s, "app-2"), "Chat"), "Talk on Music in Chat");
  assert.equal(cellTitle(channelOf(s, "app-2"), "Chat", false), "Talk on Music in Chat. Hold to talk, tap to latch");
  assert.equal(cellTitle(channelOf(s, "app-2"), "Chat", true), "On air. Hold to talk, tap to latch");
});
