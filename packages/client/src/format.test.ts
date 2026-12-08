import assert from "node:assert/strict";
import { test } from "node:test";
import { clamp, dbToLevel, volumePercent, volumeText } from "./format.ts";

test("volumePercent rounds and clamps", () => {
  assert.equal(volumePercent(0.634), 63);
  assert.equal(volumePercent(1.4), 100);
  assert.equal(volumePercent(-1), 0);
});

test("volumeText announces mute", () => {
  assert.equal(volumeText(0.5, false), "50%");
  assert.equal(volumeText(0.5, true), "50%, muted");
});

test("dbToLevel maps dBFS to 0..1", () => {
  assert.equal(dbToLevel(-120), 0);
  assert.equal(dbToLevel(-60), 0);
  assert.equal(dbToLevel(-30), 0.5);
  assert.equal(dbToLevel(0), 1);
  assert.equal(dbToLevel(6), 1);
  assert.equal(dbToLevel(-Infinity), 0);
});

test("clamp keeps a value inside the range", () => {
  assert.equal(clamp(5, 0, 1), 1);
  assert.equal(clamp(-5, 0, 1), 0);
  assert.equal(clamp(0.3, 0, 1), 0.3);
});
