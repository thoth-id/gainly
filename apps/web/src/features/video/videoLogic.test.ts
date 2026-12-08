import assert from "node:assert/strict";
import { test } from "node:test";
import type { Layer, Scene, Source } from "@app/client";
import {
  clampRect,
  draftFromSettings,
  draftIsComplete,
  EMPTY_DRAFT,
  formatPercent,
  layerListOrder,
  layerMeta,
  resolutionText,
  sceneIcon,
  sceneMeta,
  sourceDetail,
  moveRect,
  nudgeRect,
  parsePercent,
  resizeRect,
  settingsFromDraft,
  shiftIndex,
} from "./videoLogic.ts";

const R = { x: 0.2, y: 0.2, w: 0.4, h: 0.3 };

test("moveRect translates and clamps to the canvas", () => {
  assert.deepEqual(moveRect(R, 0.1, 0.1), { x: 0.3, y: 0.3, w: 0.4, h: 0.3 });
  assert.deepEqual(moveRect(R, -1, -1), { x: 0, y: 0, w: 0.4, h: 0.3 });
  assert.deepEqual(moveRect(R, 1, 1), { x: 0.6, y: 0.7, w: 0.4, h: 0.3 });
});

test("resizeRect keeps the opposite edge fixed", () => {
  assert.deepEqual(resizeRect(R, "se", 0.1, 0.1), { x: 0.2, y: 0.2, w: 0.5, h: 0.4 });
  assert.deepEqual(resizeRect(R, "nw", 0.1, 0.05), { x: 0.3, y: 0.25, w: 0.3, h: 0.25 });
  assert.deepEqual(resizeRect(R, "e", 0.1, 0.5), { x: 0.2, y: 0.2, w: 0.5, h: 0.3 });
  assert.deepEqual(resizeRect(R, "n", 0.5, -0.1), { x: 0.2, y: 0.1, w: 0.4, h: 0.4 });
});

test("resizeRect clamps to the canvas and the minimum size", () => {
  assert.deepEqual(resizeRect(R, "se", 2, 2), { x: 0.2, y: 0.2, w: 0.8, h: 0.8 });
  assert.deepEqual(resizeRect(R, "nw", -2, -2), { x: 0, y: 0, w: 0.6, h: 0.5 });
  const shrunk = resizeRect(R, "e", -2, 0, 0.05);
  assert.deepEqual(shrunk, { x: 0.2, y: 0.2, w: 0.05, h: 0.3 });
  const flipped = resizeRect(R, "w", 2, 0, 0.05);
  assert.deepEqual(flipped, { x: 0.55, y: 0.2, w: 0.05, h: 0.3 });
});

test("clampRect fixes size and position", () => {
  assert.deepEqual(clampRect({ x: 0.9, y: -1, w: 0.5, h: 0 }), { x: 0.5, y: 0, w: 0.5, h: 0.02 });
  assert.deepEqual(clampRect({ x: 0, y: 0, w: 3, h: 3 }), { x: 0, y: 0, w: 1, h: 1 });
});

test("nudgeRect moves or resizes", () => {
  assert.deepEqual(nudgeRect(R, 0.01, 0, false), { x: 0.21, y: 0.2, w: 0.4, h: 0.3 });
  assert.deepEqual(nudgeRect(R, 0.01, 0.01, true), { x: 0.2, y: 0.2, w: 0.41, h: 0.31 });
});

test("shiftIndex returns null at the ends", () => {
  assert.equal(shiftIndex(0, 3, -1), null);
  assert.equal(shiftIndex(2, 3, 1), null);
  assert.equal(shiftIndex(1, 3, 1), 2);
  assert.equal(shiftIndex(1, 3, -1), 0);
});

test("layerListOrder puts the last drawn layer first without mutating", () => {
  const layers = ["bottom", "mid", "top"];
  assert.deepEqual(layerListOrder(layers), ["top", "mid", "bottom"]);
  assert.deepEqual(layers, ["bottom", "mid", "top"]);
});

test("percent helpers", () => {
  assert.equal(formatPercent(0.725), "72.5");
  assert.equal(formatPercent(1), "100");
  assert.equal(parsePercent("50"), 0.5);
  assert.equal(parsePercent(""), null);
  assert.equal(parsePercent("101"), null);
  assert.equal(parsePercent("-1"), null);
  assert.equal(parsePercent("abc"), null);
});

test("settings drafts round trip", () => {
  assert.deepEqual(settingsFromDraft("camera", EMPTY_DRAFT), { deviceUid: null });
  assert.deepEqual(settingsFromDraft("display", { ...EMPTY_DRAFT, displayId: "7" }), { displayId: 7 });
  assert.deepEqual(settingsFromDraft("display", EMPTY_DRAFT), { displayId: null });
  assert.deepEqual(settingsFromDraft("image", { ...EMPTY_DRAFT, imageId: "i1" }), { imageId: "i1" });
  assert.deepEqual(settingsFromDraft("color", { ...EMPTY_DRAFT, color: "#112233" }), { color: "#112233" });
  const windows = [
    { windowId: 5, bundleId: "com.apple.Notes", appName: "Notes", title: "Ideas", width: 800, height: 600 },
    { windowId: 6, bundleId: null, appName: "Tool", title: "Main", width: 400, height: 300 },
  ];
  const notes = { bundleId: "com.apple.Notes", appName: "Notes", title: "Ideas" };
  assert.deepEqual(settingsFromDraft("window", { ...EMPTY_DRAFT, windowId: "5" }, windows), notes);
  assert.deepEqual(settingsFromDraft("window", { ...EMPTY_DRAFT, windowId: "6" }, windows), { bundleId: null, appName: "Tool", title: "Main" });
  assert.equal(draftFromSettings(notes, windows).windowId, "5");
  assert.equal(draftFromSettings({ ...notes, title: "Gone" }, windows).windowId, "");
  assert.deepEqual(settingsFromDraft("window", draftFromSettings({ ...notes, title: "Gone" }, windows), windows), { ...notes, title: "Gone" });
  assert.equal(draftIsComplete("window", EMPTY_DRAFT, windows), false);
  assert.equal(draftIsComplete("window", { ...EMPTY_DRAFT, windowId: "5" }, windows), true);
  assert.equal(draftIsComplete("color", EMPTY_DRAFT, windows), true);
  assert.equal(draftFromSettings({ displayId: 4 }).displayId, "4");
  assert.equal(draftFromSettings({ deviceUid: null }).deviceUid, "");
  assert.equal(draftFromSettings({ color: "#abcdef" }).color, "#abcdef");
});

const NO_CROP = { left: 0, top: 0, right: 0, bottom: 0 };
const layer = (id: string, sourceId: string, visible = true): Layer => ({ id, sourceId, rect: R, crop: NO_CROP, fit: "cover", opacity: 1, visible });
const base = { status: "idle", message: null, width: null, height: null } as const;
const camera: Source = { ...base, id: "cam", name: "Facecam", kind: "camera", settings: { deviceUid: "u1" } };
const color: Source = { ...base, id: "bg", name: "Backdrop", kind: "color", settings: { color: "#111111" } };
const pool = { cameras: [{ uid: "u1", name: "Elgato Facecam", isVirtual: false }], displays: [], images: [] };

test("sourceDetail names what the source reads", () => {
  assert.equal(sourceDetail(camera, pool), "Elgato Facecam");
  assert.equal(sourceDetail(color, pool), "#111111");
  assert.equal(sourceDetail({ ...camera, settings: { deviceUid: null } }, pool), "First camera");
});

test("layerMeta joins the kind and the detail, and says so when the source is gone", () => {
  assert.equal(layerMeta(camera, pool), "Camera · Elgato Facecam");
  assert.equal(layerMeta(undefined, pool), "Source removed");
});

test("sceneIcon follows the topmost visible layer", () => {
  const scene: Scene = { id: "s", name: "S", layers: [layer("l1", "bg"), layer("l2", "cam"), layer("l3", "bg", false)] };
  assert.equal(sceneIcon(scene, [camera, color]), "videocam");
  assert.equal(sceneIcon({ ...scene, layers: [] }, [camera, color]), "layers");
});

test("sceneMeta counts layers and marks the live and edited scene", () => {
  const scene: Scene = { id: "s", name: "S", layers: [layer("l1", "bg")] };
  assert.equal(sceneMeta(scene, false, false), "1 layer");
  assert.equal(sceneMeta(scene, true, true), "1 layer · on air");
  assert.equal(sceneMeta({ ...scene, layers: [] }, false, true), "0 layers · editing");
});

test("resolutionText", () => {
  assert.equal(resolutionText({ width: 1920, height: 1080, fps: 30 }), "1920×1080 · 30 fps");
});
