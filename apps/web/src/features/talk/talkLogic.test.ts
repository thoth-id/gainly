import assert from "node:assert/strict";
import { test } from "node:test";
import type { Channel, Command, MixId, State, Talk, TalkTarget } from "@app/client";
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
  pushToTalkOnAir,
  sendItems,
  privacySceneItems,
  sendMenuItems,
  pushToTalkLabel,
  pushToTalkTitle,
  statusBadge,
  STATUS_BADGE_LABELS,
  talkBadge,
  talkStatus,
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

const active = (target: TalkTarget): Talk["active"] => ({ open: ["chat"], close: [], latched: false, target });

function badgeOf(id: string, patch: Partial<Talk>, mic: Partial<State["mic"]> = {}): ReturnType<typeof statusBadge> {
  const s = initialState();
  s.talk = talk(patch);
  s.mic = { ...s.mic, enabled: true, active: true, ...mic };
  return statusBadge(s, channelOf(s, id));
}

test("the Mic badge shows unheard speech, then a talk, then Off, then Live or Idle", () => {
  const onAir = { active: active({ channel: "mic" }) };
  assert.equal(badgeOf("mic", { mutedSpeech: true, ...onAir })?.label, "You're muted");
  assert.equal(badgeOf("mic", { mutedSpeech: true, ...onAir })?.tone, "danger");
  assert.equal(badgeOf("mic", onAir, { enabled: false })?.label, "On air");
  assert.equal(badgeOf("mic", {}, { enabled: false })?.label, "Off");
  assert.equal(badgeOf("mic", { active: active({ channel: "app-2" }) })?.label, "Live");
  assert.deepEqual(badgeOf("mic", {})?.dot, true);
  assert.equal(badgeOf("mic", {}, { active: false })?.label, "Idle");
  assert.match(badgeOf("mic", onAir)?.title ?? "", /A talk is running.*Open because|A talk is running.*Closed/);
});

test("another channel shows On air while a talk reaches it, then its capture state", () => {
  const s = initialState();
  const other = s.channels.find((c) => c.kind !== "mic" && c.kind !== "soundboard")!;
  s.talk = talk({ active: active({ channel: other.id }) });
  assert.equal(statusBadge(s, other)?.label, "On air");
  s.talk = talk({ mutedSpeech: true });
  assert.notEqual(statusBadge(s, other)?.label, "On air");
  assert.ok(["Live", "Idle"].includes(statusBadge(s, other)?.label ?? ""));
});

test("a channel mute shows Muted, above a talk but below unheard speech", () => {
  const s = initialState();
  const mic = channelOf(s, "mic");
  const music = channelOf(s, "app-2");
  mic.muted = true;
  music.muted = true;
  s.talk = talk({ active: active("allPushToTalk") });
  mic.sends.chat.pushToTalk = true;
  music.sends.chat.pushToTalk = true;
  assert.equal(statusBadge(s, mic)?.label, "Muted");
  assert.equal(statusBadge(s, music)?.label, "Muted");
  assert.equal(statusBadge(s, channelOf(s, "soundboard")), null);
  s.talk = talk({ mutedSpeech: true });
  assert.equal(statusBadge(s, mic)?.label, "You're muted");
  mic.muted = false;
  music.muted = false;
  s.talk = talk({});
  assert.equal(statusBadge(s, music)?.label, "Live");
  channelOf(s, "soundboard").muted = true;
  assert.equal(statusBadge(s, channelOf(s, "soundboard"))?.label, "Muted");
});

test("the soundboard has a badge only while a talk reaches it", () => {
  const s = initialState();
  const board = s.channels.find((c) => c.kind === "soundboard")!;
  assert.equal(statusBadge(s, board), null);
  s.talk = talk({ active: active("allPushToTalk") });
  assert.equal(statusBadge(s, board), null);
  board.sends.chat.pushToTalk = true;
  assert.equal(statusBadge(s, board)?.label, "On air");
});

test("every badge slot lists the labels of every state", () => {
  assert.deepEqual(STATUS_BADGE_LABELS, ["You're muted", "On air", "Muted", "Live", "Idle", "Off"]);
});

test("the Privacy scene picker checks the scene in use and None, and sends the choice", () => {
  const scenes = [{ id: "a", name: "BRB" }, { id: "b", name: "Away" }];
  const sent: Command[] = [];
  const view = (sceneId: string | null) => privacySceneItems({ enabled: false, sceneId }, scenes, (c) => sent.push(c)).map((i) => (i.kind === "separator" || i.kind === "heading" ? "-" : `${i.label}:${i.checked}`));
  assert.deepEqual(view("b"), ["BRB:false", "Away:true", "-", "None (stay on the scene):false"]);
  assert.deepEqual(view(null), ["BRB:false", "Away:false", "-", "None (stay on the scene):true"]);
  for (const item of privacySceneItems({ enabled: false, sceneId: null }, scenes, (c) => sent.push(c))) if (item.kind !== "separator" && item.kind !== "heading") item.onSelect();
  assert.deepEqual(sent, [{ type: "setPrivacyScene", sceneId: "a" }, { type: "setPrivacyScene", sceneId: "b" }, { type: "setPrivacyScene", sceneId: null }]);
});

test("the mock mutes a channel in every mix and keeps each send's own mute", () => {
  const s = initialState();
  const music = channelOf(s, "app-2");
  const before = JSON.stringify(music.sends);
  assert.equal(applyCommand(s, { type: "setChannelMute", channel: music.id, muted: true }).ok, true);
  assert.equal(music.muted, true);
  assert.equal(JSON.stringify(music.sends), before);
  assert.equal(applyCommand(s, { type: "setChannelMute", channel: "nope", muted: true }).ok, false);
  applyCommand(s, { type: "setChannelMute", channel: music.id, muted: false });
  assert.equal(music.muted, false);
  assert.equal(JSON.stringify(music.sends), before);
});
