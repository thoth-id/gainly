import type { Command, Layer, Scene, Source, VideoCommand, VideoState } from "@app/client";

import { fail, ok, type Outcome } from "../../mock/outcome.ts";

let counter = 0;
const nextId = (prefix: string): string => `${prefix}-${(++counter).toString(36)}`;

const FULL = { x: 0, y: 0, w: 1, h: 1 };
const NO_CROP = { left: 0, top: 0, right: 0, bottom: 0 };

function newLayer(sourceId: string, rect = FULL, fit: Layer["fit"] = "cover"): Layer {
  return { id: nextId("layer"), sourceId, rect: { ...rect }, crop: { ...NO_CROP }, fit, opacity: 1, visible: true };
}

export function initialVideo(): VideoState {
  const base = { status: "idle", message: null } as const;
  const sources: Source[] = [
    { ...base, id: "src-camera", name: "Camera", kind: "camera", settings: { deviceUid: null }, width: 1920, height: 1080 },
    { ...base, id: "src-screen", name: "Screen", kind: "display", settings: { displayId: null }, width: 3024, height: 1964 },
    { ...base, id: "src-brb", name: "Be right back", kind: "image", settings: { imageId: "img-brb" }, width: 1920, height: 1080 },
    { ...base, id: "src-bg", name: "Backdrop", kind: "color", settings: { color: "#1b2a4a" }, width: null, height: null },
  ];
  const scenes: Scene[] = [
    { id: "scene-cam", name: "Cam", layers: [newLayer("src-camera")] },
    {
      id: "scene-screen",
      name: "Screen + Cam",
      layers: [
        newLayer("src-screen", FULL, "contain"),
        newLayer("src-camera", { x: 0.72, y: 0.7, w: 0.26, h: 0.26 }),
      ],
    },
    {
      id: "scene-brb",
      name: "Be right back",
      layers: [newLayer("src-bg"), newLayer("src-brb", FULL, "contain"), { ...newLayer("src-camera", { x: 0.72, y: 0.7, w: 0.26, h: 0.26 }), visible: false }],
    },
  ];
  const video: VideoState = {
    canvas: { width: 1920, height: 1080, fps: 30 },
    outputWindow: { open: false },
    enabled: true,
    active: true,
    reasons: ["preview"],
    activeSceneId: "scene-cam",
    scenes,
    sources,
    cameras: [
      { uid: "cam-facetime", name: "FaceTime HD Camera", isVirtual: false },
      { uid: "cam-facecam", name: "Elgato Facecam", isVirtual: false },
    ],
    displays: [
      { id: 1, name: "Built-in Retina Display", width: 3024, height: 1964, isMain: true },
      { id: 2, name: "External Display", width: 3840, height: 2160, isMain: false },
    ],
    windows: [
      { windowId: 101, bundleId: "com.apple.Terminal", appName: "Terminal", title: "zsh", width: 1200, height: 800 },
      { windowId: 102, bundleId: "com.apple.finder", appName: "Finder", title: "Downloads", width: 900, height: 600 },
      { windowId: 103, bundleId: "com.apple.Safari", appName: "Safari", title: "Start Page", width: 1440, height: 900 },
    ],
    images: [{ id: "img-brb", name: "Be right back", width: 1920, height: 1080 }],
    permissions: { camera: "granted", screen: "notDetermined" },
  };
  refreshSources(video);
  return video;
}

function refreshSources(v: VideoState): void {
  const used = new Set(v.scenes.find((s) => s.id === v.activeSceneId)?.layers.map((l) => l.sourceId));
  for (const s of v.sources) {
    s.status = used.has(s.id) ? "running" : "idle";
    s.message = null;
    if (!used.has(s.id)) continue;
    if (s.kind === "display" && v.permissions.screen !== "granted") {
      s.status = "error";
      s.message = "Screen Recording permission is missing";
    }
    if (s.kind === "window") {
      const { bundleId, appName, title } = s.settings;
      const open = v.windows.some((w) => (bundleId !== null ? w.bundleId === bundleId : w.appName === appName) && w.title === title);
      if (!open) {
        s.status = "error";
        s.message = `window not found: ${title ? `${appName} - ${title}` : appName}`;
      }
    }
    if (s.kind === "camera" && v.permissions.camera !== "granted") {
      s.status = "error";
      s.message = "Camera permission is missing";
    }
  }
}

function inUnit(n: number): boolean {
  return Number.isFinite(n) && n >= 0 && n <= 1;
}

export function isVideoCommand(c: Command): c is VideoCommand {
  switch (c.type) {
    case "setActiveScene":
    case "setOutputWindow":
    case "setVideoEnabled":
    case "requestPermission":
    case "addScene":
    case "duplicateScene":
    case "renameScene":
    case "removeScene":
    case "moveScene":
    case "addSource":
    case "updateSource":
    case "removeSource":
    case "addLayer":
    case "updateLayer":
    case "removeLayer":
    case "moveLayer":
    case "removeImage":
      return true;
    default:
      return false;
  }
}

function move<T>(list: T[], item: T, index: number): void {
  list.splice(list.indexOf(item), 1);
  list.splice(index, 0, item);
}

function validSettings(v: VideoState, kind: Source["kind"], settings: Source["settings"]): string | null {
  if (kind === "camera" && "deviceUid" in settings) {
    const uid = settings.deviceUid;
    return uid !== null && !v.cameras.some((d) => d.uid === uid) ? "camera not found" : null;
  }
  if (kind === "display" && "displayId" in settings) {
    const id = settings.displayId;
    return id !== null && !v.displays.some((d) => d.id === id) ? "display not found" : null;
  }
  if (kind === "window" && "appName" in settings) {
    return settings.appName.trim() === "" ? "window needs an app" : null;
  }
  if (kind === "image" && "imageId" in settings) {
    const id = settings.imageId;
    return id !== null && !v.images.some((i) => i.id === id) ? "image not found" : null;
  }
  if (kind === "color" && "color" in settings) {
    return /^#[0-9a-fA-F]{6}$/.test(settings.color) ? null : "color must be #rrggbb";
  }
  return "settings do not match the source kind";
}

export function applyVideoCommand(v: VideoState, c: VideoCommand): Outcome {
  const result = apply(v, c);
  if (result.ok) refreshSources(v);
  return result;
}

function apply(v: VideoState, c: VideoCommand): Outcome {
  const scene = "scene" in c ? v.scenes.find((s) => s.id === c.scene) : undefined;
  if ("scene" in c && !scene) return fail(`unknown scene: ${c.scene}`);
  const source = "source" in c && typeof c.source === "string" ? v.sources.find((s) => s.id === c.source) : undefined;
  if ("source" in c && typeof c.source === "string" && !source) return fail(`unknown source: ${c.source}`);
  const layer = scene && "layer" in c ? scene.layers.find((l) => l.id === c.layer) : undefined;
  if (scene && "layer" in c && !layer) return fail(`unknown layer: ${c.layer}`);

  switch (c.type) {
    case "setActiveScene":
      v.activeSceneId = c.scene;
      return ok;
    case "setOutputWindow":
      v.outputWindow.open = c.open;
      return ok;
    case "setVideoEnabled":
      v.enabled = c.enabled;
      return ok;
    case "requestPermission":
      v.permissions[c.kind] = "granted";
      return ok;
    case "addScene": {
      const name = c.name.trim();
      if (!name) return fail("name is empty");
      v.scenes.push({ id: nextId("scene"), name, layers: [] });
      return ok;
    }
    case "duplicateScene": {
      const name = c.name.trim();
      if (!name) return fail("name is empty");
      v.scenes.splice(v.scenes.indexOf(scene!) + 1, 0, {
        id: nextId("scene"),
        name,
        layers: scene!.layers.map((l) => ({ ...structuredClone(l), id: nextId("layer") })),
      });
      return ok;
    }
    case "renameScene": {
      const name = c.name.trim();
      if (!name) return fail("name is empty");
      scene!.name = name;
      return ok;
    }
    case "removeScene":
      if (v.scenes.length === 1) return fail("cannot remove the last scene");
      v.scenes = v.scenes.filter((s) => s !== scene);
      if (v.activeSceneId === c.scene) v.activeSceneId = v.scenes[0]!.id;
      return ok;
    case "moveScene":
      if (!Number.isInteger(c.index) || c.index < 0 || c.index >= v.scenes.length) return fail("index out of range");
      move(v.scenes, scene!, c.index);
      return ok;
    case "addSource": {
      const name = c.source.name.trim();
      if (!name) return fail("name is empty");
      const problem = validSettings(v, c.source.kind, c.source.settings);
      if (problem) return fail(problem);
      const base = { id: nextId("src"), name, status: "idle", message: null, width: 1920, height: 1080 } as const;
      v.sources.push({ ...base, ...c.source } as Source);
      return ok;
    }
    case "updateSource": {
      if (c.name !== undefined) {
        const name = c.name.trim();
        if (!name) return fail("name is empty");
        source!.name = name;
      }
      if (c.settings !== undefined) {
        const problem = validSettings(v, source!.kind, c.settings);
        if (problem) return fail(problem);
        Object.assign(source!, { settings: c.settings });
      }
      return ok;
    }
    case "removeSource":
      v.sources = v.sources.filter((s) => s !== source);
      for (const s of v.scenes) s.layers = s.layers.filter((l) => l.sourceId !== c.source);
      return ok;
    case "addLayer":
      if (!source) return fail("unknown source");
      scene!.layers.push(newLayer(source.id));
      return ok;
    case "updateLayer": {
      const l = layer!;
      if (c.rect) {
        const { x, y, w, h } = c.rect;
        if (![x, y, w, h].every(inUnit) || w <= 0 || h <= 0) return fail("rect out of range");
        l.rect = { ...c.rect };
      }
      if (c.crop) {
        const { left, top, right, bottom } = c.crop;
        if (![left, top, right, bottom].every(inUnit) || left + right >= 1 || top + bottom >= 1) return fail("crop out of range");
        l.crop = { ...c.crop };
      }
      if (c.fit) l.fit = c.fit;
      if (c.opacity !== undefined) {
        if (!inUnit(c.opacity)) return fail("opacity out of range");
        l.opacity = c.opacity;
      }
      if (c.visible !== undefined) l.visible = c.visible;
      return ok;
    }
    case "removeLayer":
      scene!.layers = scene!.layers.filter((l) => l !== layer);
      return ok;
    case "moveLayer":
      if (!Number.isInteger(c.index) || c.index < 0 || c.index >= scene!.layers.length) return fail("index out of range");
      move(scene!.layers, layer!, c.index);
      return ok;
    case "removeImage": {
      if (v.sources.some((s) => s.kind === "image" && s.settings.imageId === c.image)) return fail("image is in use");
      if (!v.images.some((i) => i.id === c.image)) return fail(`unknown image: ${c.image}`);
      v.images = v.images.filter((i) => i.id !== c.image);
      return ok;
    }
  }
}
