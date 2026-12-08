import type { Layer, Rect, Scene, Source, SourceKindId, SourceSettings, VideoState, WindowInfo, WindowSettings, IconName } from "@app/client";
import { plural } from "../../shared/format.ts";

export type Handle = "n" | "s" | "e" | "w" | "ne" | "nw" | "se" | "sw";

export const HANDLES: readonly Handle[] = ["nw", "n", "ne", "e", "se", "s", "sw", "w"];
const MIN_SIZE = 0.02;

function clamp(v: number, lo: number, hi: number): number {
  return Math.min(Math.max(v, lo), Math.max(lo, hi));
}

// Rounded so drags do not produce values like 0.30000000000000004.
function round4(v: number): number {
  return Math.round(v * 10000) / 10000;
}

export function clampRect(r: Rect, min: number = MIN_SIZE): Rect {
  const w = clamp(r.w, min, 1);
  const h = clamp(r.h, min, 1);
  return { x: round4(clamp(r.x, 0, 1 - w)), y: round4(clamp(r.y, 0, 1 - h)), w: round4(w), h: round4(h) };
}

export function moveRect(start: Rect, dx: number, dy: number): Rect {
  return clampRect({ ...start, x: start.x + dx, y: start.y + dy });
}

// dx and dy are fractions of the canvas. The edge opposite the handle stays put.
export function resizeRect(start: Rect, handle: Handle, dx: number, dy: number, min: number = MIN_SIZE): Rect {
  let left = start.x;
  let top = start.y;
  let right = start.x + start.w;
  let bottom = start.y + start.h;
  if (handle.includes("w")) left = clamp(left + dx, 0, right - min);
  if (handle.includes("e")) right = clamp(right + dx, left + min, 1);
  if (handle.includes("n")) top = clamp(top + dy, 0, bottom - min);
  if (handle.includes("s")) bottom = clamp(bottom + dy, top + min, 1);
  return { x: round4(left), y: round4(top), w: round4(right - left), h: round4(bottom - top) };
}

export function nudgeRect(start: Rect, dx: number, dy: number, resize: boolean): Rect {
  return resize ? resizeRect(start, "se", dx, dy) : moveRect(start, dx, dy);
}

export function shiftIndex(index: number, length: number, delta: number): number | null {
  const next = index + delta;
  return next < 0 || next >= length ? null : next;
}

// layers[0] is drawn first, so the top of the list is the last layer.
export function layerListOrder<T>(layers: readonly T[]): T[] {
  return [...layers].reverse();
}

export function formatPercent(fraction: number): string {
  return String(Math.round(fraction * 1000) / 10);
}

export function parsePercent(text: string): number | null {
  if (text.trim() === "") return null;
  const v = Number(text);
  if (!Number.isFinite(v) || v < 0 || v > 100) return null;
  return v / 100;
}

export interface SettingsDraft {
  deviceUid: string;
  displayId: string;
  windowId: string;
  /** The window the source already has, kept when it is not listed right now. */
  window: WindowSettings | null;
  imageId: string;
  color: string;
}

export const EMPTY_DRAFT: SettingsDraft = {
  deviceUid: "",
  displayId: "",
  windowId: "",
  window: null,
  imageId: "",
  color: "#3366ff",
};

export function windowLabel(window: { appName: string; title: string | null }): string {
  return window.title ? `${window.appName} - ${window.title}` : window.appName;
}

function sameApp(window: WindowInfo, settings: WindowSettings): boolean {
  return settings.bundleId !== null ? window.bundleId === settings.bundleId : window.bundleId === null && window.appName === settings.appName;
}

function findWindow(windows: WindowInfo[], settings: WindowSettings): WindowInfo | undefined {
  return windows.find((w) => sameApp(w, settings) && w.title === settings.title);
}

export function draftFromSettings(settings: SourceSettings, windows: WindowInfo[] = []): SettingsDraft {
  const window = "appName" in settings ? settings : null;
  const listed = window ? findWindow(windows, window) : undefined;
  return {
    window,
    windowId: listed ? String(listed.windowId) : "",
    deviceUid: "deviceUid" in settings ? (settings.deviceUid ?? "") : "",
    displayId: "displayId" in settings ? (settings.displayId === null ? "" : String(settings.displayId)) : "",
    imageId: "imageId" in settings ? (settings.imageId ?? "") : "",
    color: "color" in settings ? settings.color : EMPTY_DRAFT.color,
  };
}

// An empty selection means null, which the core resolves to its default device.
export function settingsFromDraft(kind: SourceKindId, draft: SettingsDraft, windows: WindowInfo[] = []): SourceSettings {
  switch (kind) {
    case "camera":
      return { deviceUid: draft.deviceUid || null };
    case "display":
      return { displayId: draft.displayId === "" ? null : Number(draft.displayId) };
    case "window": {
      const chosen = windows.find((w) => String(w.windowId) === draft.windowId);
      if (chosen) return { bundleId: chosen.bundleId, appName: chosen.appName, title: chosen.title };
      return draft.window ?? { bundleId: null, appName: "", title: null };
    }
    case "image":
      return { imageId: draft.imageId || null };
    case "color":
      return { color: draft.color };
  }
}

export function draftIsComplete(kind: SourceKindId, draft: SettingsDraft, windows: WindowInfo[]): boolean {
  if (kind !== "window") return true;
  const settings = settingsFromDraft(kind, draft, windows);
  return "appName" in settings && settings.appName !== "";
}

export const SOURCE_KIND_LABEL: Record<SourceKindId, string> = {
  window: "Window",
  camera: "Camera",
  display: "Display",
  image: "Image",
  color: "Color",
};

export const SOURCE_KINDS: readonly SourceKindId[] = ["window", "camera", "display", "image", "color"];

export const SOURCE_ICON: Record<SourceKindId, IconName> = {
  window: "web_asset",
  camera: "videocam",
  display: "desktop_windows",
  image: "image",
  color: "palette",
};

export function sourceDetail(source: Source, video: Pick<VideoState, "cameras" | "displays" | "images">): string {
  switch (source.kind) {
    case "camera":
      return video.cameras.find((c) => c.uid === source.settings.deviceUid)?.name ?? "First camera";
    case "display":
      return video.displays.find((d) => d.id === source.settings.displayId)?.name ?? "Main display";
    case "window":
      return windowLabel(source.settings);
    case "image":
      return video.images.find((i) => i.id === source.settings.imageId)?.name ?? "No image";
    case "color":
      return source.settings.color;
  }
}

export function layerMeta(source: Source | undefined, video: Pick<VideoState, "cameras" | "displays" | "images">): string {
  return source ? `${SOURCE_KIND_LABEL[source.kind]} · ${sourceDetail(source, video)}` : "Source removed";
}

export function sceneIcon(scene: Scene, sources: readonly Source[]): IconName {
  for (let i = scene.layers.length - 1; i >= 0; i--) {
    const layer: Layer | undefined = scene.layers[i];
    const source = layer?.visible ? sources.find((s) => s.id === layer.sourceId) : undefined;
    if (source) return SOURCE_ICON[source.kind];
  }
  return "layers";
}

function layerCountText(count: number): string {
  return plural(count, "layer");
}

export function sceneMeta(scene: Scene, live: boolean, editing: boolean): string {
  const parts = [layerCountText(scene.layers.length)];
  if (live) parts.push("on air");
  else if (editing) parts.push("editing");
  return parts.join(" · ");
}

export function resolutionText(canvas: { width: number; height: number; fps: number }): string {
  return `${canvas.width}×${canvas.height} · ${canvas.fps} fps`;
}
