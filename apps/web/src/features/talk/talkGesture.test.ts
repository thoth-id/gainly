import assert from "node:assert/strict";
import { test } from "node:test";
import { TalkGesture, TAP_MS } from "./talkGesture.ts";

function gesture(): { g: TalkGesture; at: (ms: number) => void } {
  let now = 1000;
  return { g: new TalkGesture(() => now), at: (ms) => (now = 1000 + ms) };
}

test("a press shorter than the threshold latches, a longer one stops on release", () => {
  const tap = gesture();
  assert.equal(tap.g.down(false), "start");
  tap.at(TAP_MS - 1);
  assert.equal(tap.g.up(), "latch");

  const hold = gesture();
  assert.equal(hold.g.down(false), "start");
  hold.at(TAP_MS);
  assert.equal(hold.g.up(), "stop");
});

test("the press that ends a latched talk stops it and ignores its release", () => {
  const { g } = gesture();
  assert.equal(g.down(true), "stop");
  assert.equal(g.up(), "none");
});

test("key repeat does not restart the press", () => {
  const { g, at } = gesture();
  assert.equal(g.down(false), "start");
  at(50);
  assert.equal(g.down(false), "ignore");
  at(100);
  assert.equal(g.down(false), "ignore");
  at(400);
  assert.equal(g.up(), "stop");
});

test("a cancel ends a held talk without latching and does nothing when nothing is held", () => {
  const { g, at } = gesture();
  assert.equal(g.cancel(), "none");
  g.down(false);
  at(10);
  assert.equal(g.held, true);
  assert.equal(g.cancel(), "stop");
  assert.equal(g.held, false);
  assert.equal(g.up(), "none");

  g.down(true);
  assert.equal(g.cancel(), "none");
});

test("a release without a press is ignored", () => {
  assert.equal(gesture().g.up(), "none");
});
