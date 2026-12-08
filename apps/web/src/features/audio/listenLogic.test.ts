import assert from "node:assert/strict";
import { test } from "node:test";
import { LISTEN_OPTIONS, listenAnnouncement, listenBadge, listenLabel, listenTitle, nextListen } from "./listenLogic.ts";

test("the options cycle in order and wrap around", () => {
  assert.deepEqual(LISTEN_OPTIONS, ["personal", "chat", "stream", "none"]);
  assert.equal(nextListen("personal"), "chat");
  assert.equal(nextListen("chat"), "stream");
  assert.equal(nextListen("stream"), "none");
  assert.equal(nextListen("none"), "personal");
});

test("the Personal strip only shows a reminder while something else is heard", () => {
  assert.equal(listenBadge("personal"), null);
  assert.equal(listenBadge("chat"), "Hearing Chat");
  assert.equal(listenBadge("stream"), "Hearing Stream");
  assert.equal(listenBadge("none"), "Hearing nothing");
});

test("every option has a label, an announcement and a title", () => {
  for (const listen of LISTEN_OPTIONS) {
    assert.notEqual(listenLabel(listen), "");
    assert.notEqual(listenAnnouncement(listen), "");
    assert.notEqual(listenTitle(listen), "");
  }
  assert.equal(listenAnnouncement("chat"), "Listening to Chat");
  assert.equal(listenAnnouncement("none"), "Headphones silent");
});
