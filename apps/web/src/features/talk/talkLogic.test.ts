import assert from "node:assert/strict";
import { test } from "node:test";
import type { Talk } from "@app/client";
import { initialState, applyCommand } from "../../mock/testCore.ts";
import {
  isPushToTalk,
  privacyAnnouncement,
  privacyCommand,
  pushToTalkAnnouncement,
  pushToTalkCommand,
  micBadge,
  talkBadge,
  talkStatus,
  talkToggleAnnouncement,
  talkToggleCommand,
  talkToggleTitle,
} from "./talkLogic.ts";

const talk = (patch: Partial<Talk>): Talk => ({ pushToTalk: [], active: null, mutedSpeech: false, ...patch });

test("the status shows unheard speech before a running talk", () => {
  assert.equal(talkStatus(talk({})), "idle");
  assert.equal(talkStatus(talk({ active: { open: ["chat"], close: [], latched: false } })), "onAir");
  assert.equal(talkStatus(talk({ mutedSpeech: true })), "mutedSpeech");
  assert.equal(talkStatus(talk({ mutedSpeech: true, active: { open: ["stream"], close: [], latched: true } })), "mutedSpeech");
  assert.equal(talkBadge("idle"), "");
  assert.equal(talkBadge("onAir"), "On air");
  assert.equal(talkBadge("mutedSpeech"), "You're muted");
});

test("the push-to-talk toggle flips the stored mix", () => {
  assert.equal(isPushToTalk(talk({ pushToTalk: ["chat"] }), "chat"), true);
  assert.deepEqual(pushToTalkCommand(talk({}), "chat"), { type: "setPushToTalk", mix: "chat", enabled: true });
  assert.deepEqual(pushToTalkCommand(talk({ pushToTalk: ["chat"] }), "chat"), { type: "setPushToTalk", mix: "chat", enabled: false });
  assert.equal(pushToTalkAnnouncement("Chat", true), "Push to talk on in Chat");
  assert.equal(pushToTalkAnnouncement("Chat", false), "Push to talk off in Chat");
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
  assert.deepEqual(s.talk.active, { open: ["chat"], close: ["stream"], latched: true });
  assert.equal(applyCommand(s, { type: "stopTalk" }).ok, true);
  assert.equal(s.talk.active, null);

  applyCommand(s, { type: "setPushToTalk", mix: "chat", enabled: true });
  applyCommand(s, { type: "setPushToTalk", mix: "chat", enabled: true });
  assert.deepEqual(s.talk.pushToTalk, ["chat"]);
  applyCommand(s, { type: "setPushToTalk", mix: "chat", enabled: false });
  assert.deepEqual(s.talk.pushToTalk, []);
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

test("the mock rejects a talk that names an unknown mix", () => {
  const s = initialState();
  // @ts-expect-error a bad mix id from outside the type system
  assert.equal(applyCommand(s, { type: "talk", open: ["nope"], close: [] }).ok, false);
});

test("the Talk toggle latches a talk in the push-to-talk mixes and ends a running one", () => {
  assert.equal(talkToggleCommand(talk({})), null);
  assert.deepEqual(talkToggleCommand(talk({ pushToTalk: ["chat", "stream"] })), { type: "talk", open: ["chat", "stream"], close: [], latched: true });
  const running = talk({ pushToTalk: ["chat"], active: { open: ["chat"], close: [], latched: true } });
  assert.deepEqual(talkToggleCommand(running), { type: "stopTalk" });
  assert.deepEqual(talkToggleCommand(talk({ active: { open: ["stream"], close: [], latched: false } })), { type: "stopTalk" });
});

test("the Talk toggle explains why it is off and announces its change", () => {
  assert.match(talkToggleTitle(talk({})), /push-to-talk in a mix/);
  assert.match(talkToggleTitle(talk({ pushToTalk: ["chat"] })), /until you stop/);
  assert.match(talkToggleTitle(talk({ active: { open: ["chat"], close: [], latched: true } })), /Click to stop/);
  assert.equal(talkToggleAnnouncement(talk({})), "Talk on");
  assert.equal(talkToggleAnnouncement(talk({ active: { open: ["chat"], close: [], latched: true } })), "Talk off");
});

test("the mic badge puts unheard speech and a talk before the capture state", () => {
  const mic = { enabled: true, active: true, reasons: [] };
  assert.deepEqual(micBadge(mic, talk({ mutedSpeech: true })), { label: "You're muted", tone: "danger", dot: true });
  assert.deepEqual(micBadge(mic, talk({ active: { open: ["chat"], close: [], latched: false } })), { label: "On air", tone: "success", dot: true });
  assert.deepEqual(micBadge(mic, talk({})), { label: "Live", tone: "success", dot: true });
  assert.deepEqual(micBadge({ ...mic, active: false }, talk({})), { label: "Idle", tone: "neutral", dot: false });
  assert.deepEqual(micBadge({ ...mic, enabled: false }, talk({})), { label: "Off", tone: "neutral", dot: false });
});
