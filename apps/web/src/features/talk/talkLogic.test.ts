import assert from "node:assert/strict";
import { test } from "node:test";
import type { Channel, MixId, State, Talk, TalkTarget } from "@app/client";
import { initialState, applyCommand } from "../../mock/testCore.ts";
import {
  isOnAir,
  isPushToTalk,
  onAirAnnouncement,
  onAirChannels,
  privacyAnnouncement,
  privacyCommand,
  pushToTalkAnnouncement,
  pushToTalkCommand,
  pushToTalkIconLabel,
  pushToTalkIconTitle,
  pushToTalkOnAir,
  sendItems,
  sendMenuItems,
  pushToTalkLabel,
  pushToTalkTitle,
  micBadge,
  talkBadge,
  talkStatus,
  talkToggleAnnouncement,
  talkToggleCommand,
  talkToggleTitle,
} from "./talkLogic.ts";

const talk = (patch: Partial<Talk>): Talk => ({ active: null, mutedSpeech: false, ...patch });
const channelOf = (s: State, id: string): Channel => s.channels.find((c) => c.id === id)!;
const withTalk = (mixes: MixId[], patch: Partial<Talk> = {}): State => {
  const s = initialState();
  const mic = s.channels.find((c) => c.kind === "mic")!;
  for (const mix of mixes) mic.sends[mix].pushToTalk = true;
  s.talk = talk(patch);
  return s;
};

test("the status shows unheard speech before a running talk", () => {
  assert.equal(talkStatus(talk({}), true), "idle");
  assert.equal(talkStatus(talk({ active: { open: ["chat"], close: [], latched: false, target: { channel: "mic" } } }), true), "onAir");
  assert.equal(talkStatus(talk({ mutedSpeech: true }), true), "mutedSpeech");
  assert.equal(talkStatus(talk({ mutedSpeech: true, active: { open: ["stream"], close: [], latched: true, target: { channel: "mic" } } }), true), "mutedSpeech");
  const onMusic = talk({ active: { open: ["chat"], close: [], latched: false, target: { channel: "app-2" } } });
  assert.equal(talkStatus(onMusic, false), "idle");
  assert.equal(talkStatus({ ...onMusic, mutedSpeech: true }, false), "mutedSpeech");
  assert.equal(talkBadge("idle"), "");
  assert.equal(talkBadge("onAir"), "On air");
  assert.equal(talkBadge("mutedSpeech"), "You're muted");
});

test("the push-to-talk toggle flips the stored mix of its channel", () => {
  const on = withTalk(["chat"]);
  const off = withTalk([]);
  assert.equal(isPushToTalk(channelOf(on, "mic"), "chat"), true);
  assert.deepEqual(pushToTalkCommand(channelOf(off, "mic"), "chat"), { type: "setPushToTalk", mix: "chat", enabled: true });
  assert.deepEqual(pushToTalkCommand(channelOf(on, "mic"), "chat"), { type: "setPushToTalk", mix: "chat", enabled: false });
  const music = channelOf(off, "app-2");
  assert.deepEqual(pushToTalkCommand(music, "stream"), { type: "setPushToTalk", mix: "stream", enabled: true, channel: "app-2" });
  music.sends.stream.pushToTalk = true;
  assert.deepEqual(pushToTalkCommand(music, "stream"), { type: "setPushToTalk", mix: "stream", enabled: false, channel: "app-2" });
});

test("the push-to-talk texts name the channel unless it is the Mic", () => {
  const s = initialState();
  const mic = channelOf(s, "mic");
  const music = channelOf(s, "app-2");
  assert.equal(pushToTalkLabel(mic, "Chat"), "Push to talk in Chat");
  assert.equal(pushToTalkLabel(music, "Chat"), "Push to talk for Music in Chat");
  assert.equal(pushToTalkAnnouncement(mic, "Chat", true), "Push to talk on in Chat");
  assert.equal(pushToTalkAnnouncement(mic, "Chat", false), "Push to talk off in Chat");
  assert.equal(pushToTalkAnnouncement(music, "Chat", true), "Push to talk for Music on in Chat");
  assert.equal(pushToTalkTitle(mic, "Chat", false), "Make the mic silent in Chat until a Talk key opens it");
  assert.equal(pushToTalkTitle(music, "Chat", false), "Make Music silent in Chat until a Talk key opens it");
  assert.equal(pushToTalkTitle(music, "Chat", true), "Music is silent in Chat unless a Talk key opens it. Click to turn off");
});

test("the cell icon names the state and the action, and says when it is on air", () => {
  const s = initialState();
  const mic = channelOf(s, "mic");
  const music = channelOf(s, "app-2");
  assert.equal(pushToTalkIconLabel(mic, "Chat", false), "Push to talk in Chat, on. Turn off");
  assert.equal(pushToTalkIconLabel(music, "Chat", false), "Push to talk for Music in Chat, on. Turn off");
  assert.equal(pushToTalkIconLabel(music, "Chat", true), "Push to talk for Music in Chat, on air. Turn off");
  assert.equal(pushToTalkIconTitle(music, "Chat", false), "Music is silent in Chat unless a Talk key opens it. Click to turn off");
  assert.equal(pushToTalkIconTitle(music, "Chat", true), "On air in Chat. Click to turn push to talk off");
});

test("a cell is on air when the talk reaches its channel and opens its mix", () => {
  const s = withTalk([], { active: { open: ["chat"], close: [], latched: false, target: { channel: "app-2" } } });
  assert.equal(pushToTalkOnAir(s, "app-2", "chat"), true);
  assert.equal(pushToTalkOnAir(s, "app-2", "stream"), false);
  assert.equal(pushToTalkOnAir(s, "mic", "chat"), false);
  s.talk.active = { open: ["chat"], close: [], latched: false, target: "allPushToTalk" };
  assert.equal(pushToTalkOnAir(s, "mic", "chat"), true);
  assert.equal(pushToTalkOnAir(s, "app-2", "chat"), false);
  channelOf(s, "app-2").sends.stream.pushToTalk = true;
  assert.equal(pushToTalkOnAir(s, "app-2", "chat"), true);
  assert.equal(pushToTalkOnAir(withTalk([]), "mic", "chat"), false);
});

test("the channel menu groups Push to talk and Mute under a heading per visible mix", () => {
  const s = initialState();
  const music = channelOf(s, "app-2");
  music.sends.stream.pushToTalk = true;
  music.sends.chat.muted = true;
  const label = (mix: MixId): string => ({ personal: "Personal", chat: "Chat", stream: "Stream" })[mix];
  const ptt: [MixId, boolean][] = [];
  const mute: [MixId, boolean][] = [];
  const handlers = { label, mark: () => null, onPushToTalk: (m: MixId, on: boolean) => ptt.push([m, on]), onMute: (m: MixId, on: boolean) => mute.push([m, on]) };
  const items = sendMenuItems(music, s.mixes, handlers);
  assert.deepEqual(
    items.map((i) => (i.kind === "heading" ? i.label : i.kind === "separator" ? "-" : `${i.label}:${i.checked}:${i.icon}`)),
    ["Personal", "Push to talk:false:mic", "Mute:false:volume_off", "Chat", "Push to talk:false:mic", "Mute:true:volume_off", "Stream", "Push to talk:true:mic", "Mute:false:volume_off"],
  );
  for (const item of items) if (item.kind !== "heading" && item.kind !== "separator") item.onSelect();
  assert.deepEqual(ptt, [["personal", true], ["chat", true], ["stream", false]]);
  assert.deepEqual(mute, [["personal", true], ["chat", false], ["stream", true]]);

  const hidden = s.mixes.map((m) => (m.id === "chat" ? { ...m, hidden: true } : m));
  const labels = sendMenuItems(music, hidden, handlers).filter((i) => i.kind === "heading").map((i) => (i.kind === "heading" ? i.label : ""));
  assert.deepEqual(labels, ["Personal", "Stream"]);
});

test("a send cell menu has the Push to talk and Mute items of that send alone", () => {
  const s = initialState();
  const music = channelOf(s, "app-2");
  music.sends.chat.muted = true;
  music.sends.stream.pushToTalk = true;
  const calls: string[] = [];
  const actions = { onPushToTalk: (m: MixId, on: boolean) => calls.push(`ptt:${m}:${on}`), onMute: (m: MixId, on: boolean) => calls.push(`mute:${m}:${on}`) };
  const view = (mix: MixId): string[] => sendItems(music, mix, actions).map((i) => (i.kind === "heading" || i.kind === "separator" ? "-" : `${i.label}:${i.checked}`));
  assert.deepEqual(view("chat"), ["Push to talk:false", "Mute:true"]);
  assert.deepEqual(view("stream"), ["Push to talk:true", "Mute:false"]);
  for (const mix of ["chat", "stream"] as const) for (const item of sendItems(music, mix, actions)) if (item.kind !== "heading" && item.kind !== "separator") item.onSelect();
  assert.deepEqual(calls, ["ptt:chat:true", "mute:chat:false", "ptt:stream:false", "mute:stream:true"]);
});

test("the channels on air follow the talk target, with allPushToTalk read live", () => {
  const ids = (s: State): string[] => onAirChannels(s).map((c) => c.id);
  const running = (target: TalkTarget): State => {
    const s = withTalk([], { active: { open: ["chat"], close: [], latched: false, target } });
    channelOf(s, "app-2").sends.stream.pushToTalk = true;
    return s;
  };
  assert.deepEqual(ids(withTalk([])), []);
  assert.deepEqual(ids(running({ channel: "mic" })), ["mic"]);
  assert.deepEqual(ids(running({ channel: "app-2" })), ["app-2"]);
  assert.deepEqual(ids(running({ channel: "gone" })), []);
  assert.deepEqual(ids(running("allPushToTalk")), ["mic", "app-2"]);
  assert.equal(isOnAir(running("allPushToTalk"), "app-2"), true);
  assert.equal(isOnAir(running({ channel: "app-2" }), "mic"), false);
});

test("a talk on other channels is announced by name, also while the Mic is on air", () => {
  const s = withTalk([], { active: { open: ["chat"], close: [], latched: false, target: { channel: "app-2" } } });
  assert.equal(onAirAnnouncement(s), "On air: Music");
  s.talk.active = { open: ["chat"], close: [], latched: false, target: { channel: "mic" } };
  assert.equal(onAirAnnouncement(s), "");
  s.talk.active = { open: ["chat"], close: [], latched: false, target: "allPushToTalk" };
  channelOf(s, "app-2").sends.chat.pushToTalk = true;
  assert.equal(onAirAnnouncement(s), "On air: Music");
  assert.equal(onAirAnnouncement(withTalk([])), "");
});

test("the privacy toggle flips and announces the new state", () => {
  assert.deepEqual(privacyCommand({ enabled: false, sceneId: null }), { type: "setPrivacy", enabled: true });
  assert.deepEqual(privacyCommand({ enabled: true, sceneId: null }), { type: "setPrivacy", enabled: false });
  assert.equal(privacyAnnouncement({ enabled: false, sceneId: null }), "Privacy on");
  assert.equal(privacyAnnouncement({ enabled: true, sceneId: null }), "Privacy off");
});

test("the mock core runs talk, push-to-talk and privacy", () => {
  const s = initialState();
  assert.equal(applyCommand(s, { type: "talk", open: ["chat"], close: ["stream"], latched: true }).ok, true);
  assert.deepEqual(s.talk.active, { open: ["chat"], close: ["stream"], target: { channel: "mic" }, latched: true });
  assert.equal(applyCommand(s, { type: "stopTalk" }).ok, true);
  assert.equal(s.talk.active, null);

  applyCommand(s, { type: "setPushToTalk", mix: "chat", enabled: true });
  applyCommand(s, { type: "setPushToTalk", mix: "chat", enabled: true });
  const micSends = () => s.channels.find((c) => c.kind === "mic")!.sends;
  assert.equal(micSends().chat.pushToTalk, true);
  applyCommand(s, { type: "setPushToTalk", mix: "chat", enabled: false });
  assert.equal(micSends().chat.pushToTalk, false);
});

test("the mock core sets push-to-talk per channel and resolves the talk target", () => {
  const s = initialState();
  assert.equal(applyCommand(s, { type: "setPushToTalk", mix: "stream", enabled: true, channel: "app-2" }).ok, true);
  assert.equal(channelOf(s, "app-2").sends.stream.pushToTalk, true);
  assert.equal(channelOf(s, "mic").sends.stream.pushToTalk, false);
  assert.equal(applyCommand(s, { type: "setPushToTalk", mix: "stream", enabled: true, channel: "gone" }).ok, false);

  assert.equal(applyCommand(s, { type: "talk", open: ["stream"], close: [], target: { channel: "app-2" } }).ok, true);
  assert.deepEqual(s.talk.active?.target, { channel: "app-2" });
  assert.equal(applyCommand(s, { type: "talk", open: ["stream"], close: [], target: "allPushToTalk" }).ok, true);
  assert.equal(s.talk.active?.target, "allPushToTalk");
  assert.equal(applyCommand(s, { type: "talk", open: ["stream"], close: [], target: { channel: "gone" } }).ok, false);
});

test("the mock privacy switches to its scene and restores the one before", () => {
  const s = initialState();
  const before = s.video.activeSceneId;
  applyCommand(s, { type: "talk", open: ["chat"], close: [] });
  applyCommand(s, { type: "setPrivacy", enabled: true });
  assert.equal(s.privacy.enabled, true);
  assert.equal(s.talk.active, null);
  assert.equal(s.video.activeSceneId, s.privacy.sceneId);
  applyCommand(s, { type: "setPrivacy", enabled: false });
  assert.equal(s.privacy.enabled, false);
  assert.equal(s.video.activeSceneId, before);

  assert.equal(applyCommand(s, { type: "setPrivacyScene", sceneId: null }).ok, true);
  applyCommand(s, { type: "setPrivacy", enabled: true });
  assert.equal(s.video.activeSceneId, before);
  assert.equal(applyCommand(s, { type: "setPrivacyScene", sceneId: "gone" }).ok, false);
});

test("the mock ends a talk when its only target is removed and keeps an allPushToTalk one", () => {
  const s = initialState();
  applyCommand(s, { type: "talk", open: ["chat"], close: [], target: { channel: "app-2" } });
  assert.equal(applyCommand(s, { type: "removeChannel", channel: "app-1" }).ok, true);
  assert.deepEqual(s.talk.active?.target, { channel: "app-2" });
  assert.equal(applyCommand(s, { type: "removeChannel", channel: "app-2" }).ok, true);
  assert.equal(s.talk.active, null);

  applyCommand(s, { type: "talk", open: ["chat"], close: [], target: "allPushToTalk" });
  assert.equal(applyCommand(s, { type: "removeChannel", channel: "app-3" }).ok, true);
  assert.equal(s.talk.active?.target, "allPushToTalk");
});

test("the mock rejects a talk that names an unknown mix", () => {
  const s = initialState();
  // @ts-expect-error a bad mix id from outside the type system
  assert.equal(applyCommand(s, { type: "talk", open: ["nope"], close: [] }).ok, false);
});

test("the Talk toggle latches a talk in the push-to-talk mixes and ends a running one", () => {
  assert.equal(talkToggleCommand(withTalk([])), null);
  assert.deepEqual(talkToggleCommand(withTalk(["chat", "stream"])), { type: "talk", open: ["chat", "stream"], close: [], latched: true });
  const running = withTalk(["chat"], { active: { open: ["chat"], close: [], latched: true, target: { channel: "mic" } } });
  assert.deepEqual(talkToggleCommand(running), { type: "stopTalk" });
  assert.deepEqual(talkToggleCommand(withTalk([], { active: { open: ["stream"], close: [], latched: false, target: { channel: "mic" } } })), { type: "stopTalk" });
});

test("the Talk toggle explains why it is off and announces its change", () => {
  assert.match(talkToggleTitle(withTalk([])), /push-to-talk in a mix/);
  assert.match(talkToggleTitle(withTalk(["chat"])), /until you stop/);
  assert.match(talkToggleTitle(withTalk([], { active: { open: ["chat"], close: [], latched: true, target: { channel: "mic" } } })), /Click to stop/);
  assert.equal(talkToggleAnnouncement(talk({})), "Talk on");
  assert.equal(talkToggleAnnouncement(talk({ active: { open: ["chat"], close: [], latched: true, target: { channel: "mic" } } })), "Talk off");
});

test("the mic badge puts unheard speech and a talk before the capture state", () => {
  const mic = { enabled: true, active: true, reasons: [] };
  assert.deepEqual(micBadge(mic, talk({ mutedSpeech: true }), true), { label: "You're muted", tone: "danger", dot: true });
  assert.deepEqual(micBadge(mic, talk({ active: { open: ["chat"], close: [], latched: false, target: { channel: "mic" } } }), true), { label: "On air", tone: "success", dot: true });
  assert.deepEqual(micBadge(mic, talk({ active: { open: ["chat"], close: [], latched: false, target: { channel: "app-2" } } }), false), { label: "Live", tone: "success", dot: true });
  assert.deepEqual(micBadge(mic, talk({}), false), { label: "Live", tone: "success", dot: true });
  assert.deepEqual(micBadge({ ...mic, active: false }, talk({}), false), { label: "Idle", tone: "neutral", dot: false });
  assert.deepEqual(micBadge({ ...mic, enabled: false }, talk({}), false), { label: "Off", tone: "neutral", dot: false });
});
