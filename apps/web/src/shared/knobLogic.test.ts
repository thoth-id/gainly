import assert from "node:assert/strict";
import { test } from "node:test";
import { arcPath, dragToValue, keyToValue, valueToAngle, wheelToValue } from "./knobLogic.ts";

test("valueToAngle sweeps 270 degrees around the top", () => {
  assert.equal(valueToAngle(0), -135);
  assert.equal(valueToAngle(0.5), 0);
  assert.equal(valueToAngle(1), 135);
  assert.equal(valueToAngle(2), 135);
});

test("dragToValue raises the value when dragging up and clamps", () => {
  assert.equal(dragToValue(0.5, -80, false), 1);
  assert.equal(dragToValue(0.5, 16, false), 0.4);
  assert.equal(dragToValue(0.5, -1000, false), 1);
  assert.equal(dragToValue(0.5, 1000, false), 0);
});

test("dragToValue is ten times finer with Shift", () => {
  assert.equal(dragToValue(0.5, -16, true), 0.51);
  assert.equal(dragToValue(0.5, -16, false), 0.6);
});

test("keyToValue follows range input keys", () => {
  assert.equal(keyToValue(0.5, "ArrowUp"), 0.51);
  assert.equal(keyToValue(0.5, "ArrowLeft"), 0.49);
  assert.equal(keyToValue(0.5, "PageUp"), 0.6);
  assert.equal(keyToValue(0.5, "PageDown"), 0.4);
  assert.equal(keyToValue(0.5, "Home"), 0);
  assert.equal(keyToValue(0.5, "End"), 1);
  assert.equal(keyToValue(1, "ArrowUp"), 1);
  assert.equal(keyToValue(0.3, "m"), null);
});

test("wheelToValue moves one step per tick", () => {
  assert.equal(wheelToValue(0.5, -100, false), 0.52);
  assert.equal(wheelToValue(0.5, 100, false), 0.48);
  assert.equal(wheelToValue(0.5, -100, true), 0.5);
});

test("arcPath starts and ends on the circle", () => {
  assert.equal(arcPath(24, 24, 20, 0, 90), "M 24.00 4.00 A 20 20 0 0 1 44.00 24.00");
  assert.match(arcPath(24, 24, 20, -135, 135), /A 20 20 0 1 1/);
});
