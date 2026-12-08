import assert from "node:assert/strict";
import { test } from "node:test";
import { MAX_NAME, editChanges, isDrag, nameProblem } from "./editLogic.ts";

test("isDrag is false below the threshold and true at or beyond it", () => {
  assert.equal(isDrag(0, 0), false);
  assert.equal(isDrag(2, 2), false);
  assert.equal(isDrag(4, 0), true);
  assert.equal(isDrag(-3, 3), true);
});

test("nameProblem rejects empty and too long names", () => {
  assert.notEqual(nameProblem("   "), null);
  assert.equal(nameProblem("Browser"), null);
  assert.equal(nameProblem("a".repeat(MAX_NAME)), null);
  assert.notEqual(nameProblem("a".repeat(MAX_NAME + 1)), null);
});

const initial = { name: "Browser", appearance: { icon: null, color: null } };

test("editChanges sends nothing when nothing changed", () => {
  assert.deepEqual(editChanges(initial, { ...initial, name: " Browser " }, true), { name: null, appearance: null });
});

test("editChanges sends only the rename", () => {
  assert.deepEqual(editChanges(initial, { ...initial, name: " Music " }, true), { name: "Music", appearance: null });
});

test("editChanges sends only the icon and keeps the stored color", () => {
  const stored = { name: "Browser", appearance: { icon: null, color: "blue" as const } };
  const draft = { ...stored, appearance: { icon: "music" as const, color: "red" as const } };
  assert.deepEqual(editChanges(stored, draft, true), { name: null, appearance: { icon: "music", color: "blue" } });
});

test("editChanges ignores a color change on its own", () => {
  const draft = { ...initial, appearance: { icon: null, color: "blue" as const } };
  assert.deepEqual(editChanges(initial, draft, true), { name: null, appearance: null });
});

test("editChanges ignores the name when it is not editable", () => {
  assert.deepEqual(editChanges(initial, { ...initial, name: "Other" }, false), { name: null, appearance: null });
});
