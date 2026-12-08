import assert from "node:assert/strict";
import { test } from "node:test";
import { anchoredPosition, isContextKey, isTextEditable, pointerPosition } from "./menuLogic.ts";

const viewport = { width: 800, height: 600 };
const menu = { width: 200, height: 150 };

test("pointerPosition opens at the pointer when it fits", () => {
  assert.deepEqual(pointerPosition({ x: 100, y: 120 }, menu, viewport), { left: 100, top: 120 });
});

test("pointerPosition keeps the menu inside the viewport", () => {
  assert.deepEqual(pointerPosition({ x: 790, y: 590 }, menu, viewport), { left: 592, top: 442 });
  assert.deepEqual(pointerPosition({ x: -5, y: 2 }, menu, viewport), { left: 8, top: 8 });
});

test("anchoredPosition sits under the trigger, right-aligned", () => {
  const anchor = { left: 300, top: 100, right: 330, bottom: 130 };
  assert.deepEqual(anchoredPosition(anchor, menu, viewport), { left: 130, top: 134 });
});

test("anchoredPosition flips above when there is no room below", () => {
  const anchor = { left: 300, top: 500, right: 330, bottom: 530 };
  assert.deepEqual(anchoredPosition(anchor, menu, viewport), { left: 130, top: 346 });
});

test("isContextKey accepts the menu key and Shift+F10 only", () => {
  assert.equal(isContextKey("ContextMenu", false), true);
  assert.equal(isContextKey("F10", true), true);
  assert.equal(isContextKey("F10", false), false);
  assert.equal(isContextKey("a", true), false);
});

test("isTextEditable keeps the browser menu for text fields only", () => {
  const el = (tagName: string, type?: string, isContentEditable = false) => ({ tagName, type, isContentEditable });
  assert.equal(isTextEditable(el("INPUT", "text")), true);
  assert.equal(isTextEditable(el("INPUT", "search")), true);
  assert.equal(isTextEditable(el("TEXTAREA")), true);
  assert.equal(isTextEditable(el("DIV", undefined, true)), true);
  assert.equal(isTextEditable(el("INPUT", "checkbox")), false);
  assert.equal(isTextEditable(el("INPUT", "range")), false);
  assert.equal(isTextEditable(el("BUTTON")), false);
  assert.equal(isTextEditable(el("DIV")), false);
});
