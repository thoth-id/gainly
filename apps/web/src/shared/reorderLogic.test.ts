import assert from "node:assert/strict";
import { test } from "node:test";
import { clampIndex, indexAfterDrop, keyStep, movedText, reorderMenuItems, slotAt, slotForIndex } from "./reorderLogic.ts";

test("slotAt counts the items whose middle is before the pointer", () => {
  const mids = [10, 30, 50];
  assert.equal(slotAt(mids, 0), 0);
  assert.equal(slotAt(mids, 20), 1);
  assert.equal(slotAt(mids, 40), 2);
  assert.equal(slotAt(mids, 99), 3);
});

test("indexAfterDrop accounts for the lifted item", () => {
  assert.equal(indexAfterDrop(0, 3), 2);
  assert.equal(indexAfterDrop(2, 0), 0);
  assert.equal(indexAfterDrop(1, 1), 1);
  assert.equal(indexAfterDrop(1, 2), 1);
});

test("slotForIndex is the inverse for keyboard moves", () => {
  for (const [from, to] of [[0, 2], [2, 0], [1, 1], [0, 1]] as const) {
    assert.equal(indexAfterDrop(from, slotForIndex(from, to)), to);
  }
});

test("keyStep and clampIndex", () => {
  assert.equal(keyStep("ArrowUp"), -1);
  assert.equal(keyStep("ArrowRight"), 1);
  assert.equal(keyStep("a"), null);
  assert.equal(clampIndex(-1, 3), 0);
  assert.equal(clampIndex(5, 3), 2);
});

test("movedText names the new position", () => {
  assert.equal(movedText("Camera", 1, 3), "Camera moved to position 2 of 3");
});

test("reorderMenuItems disables the entry that has no target", () => {
  const moved: number[] = [];
  const [first, second] = reorderMenuItems(null, 3, (i) => moved.push(i), "stack");
  assert.deepEqual([first, second].map((i) => (i && i.kind !== "separator" ? [i.label, i.disabled] : null)), [["Move up", true], ["Move down", false]]);
  if (first?.kind !== "separator") first?.onSelect();
  if (second?.kind !== "separator") second?.onSelect();
  assert.deepEqual(moved, [3]);
});
