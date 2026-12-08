import assert from "node:assert/strict";
import { test } from "node:test";
import { existsSync, readdirSync } from "node:fs";
import { buildRegistry } from "../features/registry.ts";
import type { FeatureModule, FeatureShortcut, ViewSpec } from "../features/types.ts";
import { canHandleKey, digitOf, findShortcut as find, fkeyOf, isTypingTarget, shortcutAttr as attrOf, slotOf, type KeyEventLike } from "./shortcuts.ts";

const VIEW_IDS = ["audio", "flow", "soundboard", "video", "devices", "nowplaying"];
const view = (id: string): ViewSpec => ({ id, label: id, icon: "tune", description: () => "", component: () => null });

const folders = readdirSync(new URL("../features/", import.meta.url), { withFileTypes: true }).filter((d) => d.isDirectory() && existsSync(new URL(`../features/${d.name}/shortcuts.ts`, import.meta.url)));
const featureModules: FeatureModule[] = await Promise.all(
  folders.map(async (d, order) => {
    const loaded = (await import(`../features/${d.name}/shortcuts.ts`)) as Record<string, readonly FeatureShortcut[]>;
    return { id: d.name, order: order + 1, shortcuts: Object.values(loaded).flat() };
  }),
);
const { shortcuts: SHORTCUTS } = buildRegistry([{ id: "views", order: 0, views: VIEW_IDS.map(view) }, ...featureModules]);

const findShortcut = (e: KeyEventLike) => find(e, SHORTCUTS);
const shortcutAttr = (id: string): string => attrOf(SHORTCUTS.find((d) => d.id === id) ?? { keys: [] });

function ev(patch: Partial<KeyEventLike>): KeyEventLike {
  return { key: "", code: "", shiftKey: false, ctrlKey: false, metaKey: false, altKey: false, target: { tagName: "BODY" }, ...patch };
}

test("typing targets are ignored", () => {
  assert.equal(isTypingTarget({ tagName: "INPUT", type: "text" }), true);
  assert.equal(isTypingTarget({ tagName: "INPUT" }), true);
  assert.equal(isTypingTarget({ tagName: "INPUT", type: "number" }), true);
  assert.equal(isTypingTarget({ tagName: "TEXTAREA" }), true);
  assert.equal(isTypingTarget({ tagName: "SELECT" }), true);
  assert.equal(isTypingTarget({ tagName: "DIV", isContentEditable: true }), true);
  assert.equal(isTypingTarget({ tagName: "INPUT", type: "range" }), false);
  assert.equal(isTypingTarget({ tagName: "INPUT", type: "checkbox" }), false);
  assert.equal(isTypingTarget({ tagName: "BUTTON" }), false);
  assert.equal(isTypingTarget(null), false);
});

test("browser modifier combos and composition are ignored", () => {
  assert.equal(canHandleKey(ev({ key: "t", metaKey: true })), false);
  assert.equal(canHandleKey(ev({ key: "t", ctrlKey: true })), false);
  assert.equal(canHandleKey(ev({ key: "t", altKey: true })), false);
  assert.equal(canHandleKey(ev({ key: "t", isComposing: true })), false);
  assert.equal(canHandleKey(ev({ key: "t" })), true);
});

test("letters match case-insensitively without shift", () => {
  assert.equal(findShortcut(ev({ key: "m", code: "KeyM" }))?.id, "toggleMute");
  assert.equal(findShortcut(ev({ key: "M", code: "KeyM" }))?.id, "toggleMute");
  assert.equal(findShortcut(ev({ key: "M", code: "KeyM", shiftKey: true })), null);
  assert.equal(findShortcut(ev({ key: "m", target: { tagName: "INPUT", type: "text" } })), null);
  assert.equal(findShortcut(ev({ key: "m", target: { tagName: "INPUT", type: "range" } }))?.id, "toggleMute");
});

test("question mark works with and without the shift flag", () => {
  assert.equal(findShortcut(ev({ key: "?", code: "Slash", shiftKey: true }))?.id, "help");
  assert.equal(findShortcut(ev({ key: "?", code: "Slash" }))?.id, "help");
});

test("digits go to the six views, shift digits pick strips", () => {
  VIEW_IDS.forEach((id, i) => assert.equal(findShortcut(ev({ key: String(i + 1), code: `Digit${i + 1}` }))?.id, `show:${id}`));
  assert.equal(findShortcut(ev({ key: "7", code: "Digit7" })), null);
  assert.equal(findShortcut(ev({ key: "&", code: "Digit1" }))?.id, "show:audio");
  assert.equal(findShortcut(ev({ key: "#", code: "Digit3", shiftKey: true }))?.id, "focusStrip");
  assert.equal(digitOf({ code: "Digit3" }), 3);
  assert.equal(digitOf({ code: "Digit0" }), null);
  assert.equal(digitOf({ code: "KeyA" }), null);
});

test("F1 to F9 take scenes live, and the letter view shortcuts are gone", () => {
  assert.equal(findShortcut(ev({ key: "F1", code: "F1" }))?.id, "goScene");
  assert.equal(findShortcut(ev({ key: "F9", code: "F9" }))?.id, "goScene");
  assert.equal(findShortcut(ev({ key: "F10", code: "F10" })), null);
  assert.equal(findShortcut(ev({ key: "F2", code: "F2", shiftKey: true })), null);
  assert.equal(fkeyOf({ key: "F4" }), 4);
  assert.equal(fkeyOf({ key: "f" }), null);
  assert.equal(slotOf({ key: "F7", code: "F7" }), 7);
  assert.equal(slotOf({ key: "3", code: "Digit3" }), 3);
  for (const key of ["a", "v", "f", "n", "s"]) {
    const def = findShortcut(ev({ key, code: `Key${key.toUpperCase()}` }));
    assert.ok(!def || !def.id.startsWith("show:"), key);
  }
});

test("no two shortcuts match the same key", () => {
  const seen = new Set<string>();
  for (const d of SHORTCUTS) {
    const id = JSON.stringify(d.spec);
    assert.equal(seen.has(id), false, d.id);
    seen.add(id);
  }
});

test("shortcutAttr expands ranges", () => {
  assert.equal(shortcutAttr("toggleMute"), "M");
  assert.equal(shortcutAttr("goScene"), "F1 F2 F3 F4 F5 F6 F7 F8 F9");
  assert.equal(shortcutAttr("show:devices"), "5");
  assert.ok(shortcutAttr("focusStrip").startsWith("Shift+1 Shift+2"));
});

test("the soundboard has its own stop key", () => {
  assert.equal(findShortcut(ev({ key: ".", code: "Period" }))?.id, "stopSounds");
  assert.equal(findShortcut(ev({ key: ".", code: "Period", target: { tagName: "INPUT", type: "text" } })), null);
});

test("L cycles what the headphones play, in the audio scope", () => {
  const def = findShortcut(ev({ key: "l", code: "KeyL" }));
  assert.equal(def?.id, "cycleListen");
  assert.equal(def?.scope, "audio");
  assert.equal(shortcutAttr("cycleListen"), "L");
});

test("X pauses or resumes media everywhere", () => {
  const def = findShortcut(ev({ key: "x", code: "KeyX" }));
  assert.equal(def?.id, "pauseMedia");
  assert.equal(def?.scope, "global");
  assert.equal(shortcutAttr("pauseMedia"), "X");
});

test("B turns Privacy on or off everywhere", () => {
  const def = findShortcut(ev({ key: "b", code: "KeyB" }));
  assert.equal(def?.id, "privacy");
  assert.equal(def?.scope, "global");
  assert.equal(shortcutAttr("privacy"), "B");
});
