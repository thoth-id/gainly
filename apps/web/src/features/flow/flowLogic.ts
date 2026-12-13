import { volumePercent, type Appearance, type Channel, type EffectKind, type Mix, type MixId, type SourceKindId, type State, type GlyphId } from "@app/client";
import type { AudioTarget } from "../audio/target.ts";
import type { LevelKey } from "../../core/meterBus.ts";
import type { Tone } from "../../shared/ui/Badge.tsx";
import { MIX_META, CHANNEL_ICON, destinationText } from "../../shared/mixMeta.ts";
import { appHome, buildApps } from "../audio/routing.ts";
import { plural } from "../../shared/format.ts";
import { noiseStatus, paramText } from "../effects/effectsLogic.ts";

export type FlowLine = "solid" | "dashed" | "dotted";
export type BadgeTone = "ok" | "bad" | "live" | "plain";

export type FlowIcon =
  | "mic"
  | "app"
  | "system"
  | "alerts"
  | "sound"
  | "noise"
  | "gain"
  | "processing"
  | "inputs"
  | "channels"
  | "levels"
  | "destinations"
  | "mixes"
  | "speaker"
  | "virtualMic"
  | "stream"
  | "camera"
  | "display"
  | "window"
  | "image"
  | "color"
  | "scene"
  | "sources"
  | "output";

interface FlowBadge {
  text: string;
  tone: BadgeTone;
}

type FlowAction = { type: "channel"; channelId: string } | { type: "mix"; mixId: MixId } | { type: "scene"; sceneId: string };

interface FlowRef {
  id: string;
  name: string;
  appearance: Appearance;
  fallback: GlyphId;
  mix: MixId | null;
}

/** One mix a channel card can send to; `on` is false when the send is muted or at 0. */
export interface FlowSend {
  ref: FlowRef;
  on: boolean;
  muted: boolean;
}

/** One step listed inside a card, in signal order. */
export interface FlowStage {
  /** The effect id. */
  key: string;
  kind: EffectKind;
  icon: FlowIcon;
  title: string;
  detail: string;
  badges: FlowBadge[];
}

export interface FlowNode {
  id: string;
  kind: string;
  title: string;
  meta: string;
  sends: FlowSend[] | null;
  stages: FlowStage[];
  state: string | null;
  badges: FlowBadge[];
  tile: { appearance: Appearance; fallback: GlyphId } | null;
  emoji: string | null;
  appIcon: { bundleId: string; version: string | null; dim: boolean } | null;
  icon: FlowIcon;
  muted: boolean;
  /** An app that is not running; the Sources column folds these into one summary item. */
  closed: boolean;
  level: LevelKey | null;
  action: FlowAction | null;
}

export interface FlowEdge {
  id: string;
  from: string;
  to: string;
  line: FlowLine;
  /** Carries sound, or could right now. Edges that are not active are drawn only on the path of the selected card. */
  active: boolean;
  /** Signal is moving along it now: a soft dash runs on the line. Only for solid edges. */
  animated: boolean;
  label: string | null;
}

export interface FlowColumn {
  id: string;
  title: string;
  noun: string;
  icon: FlowIcon;
  nodes: FlowNode[];
  /** Only on the processing column: one entry per channel, in the Channels column order, null where the channel has no processing. */
  slots?: (FlowNode | null)[];
}

interface LegendItem {
  line: FlowLine;
  text: string;
}

export interface FlowModel {
  columns: FlowColumn[];
  edges: FlowEdge[];
  legend: LegendItem[];
  hiddenMixes: MixId[];
}

const node = (n: Partial<FlowNode> & Pick<FlowNode, "id" | "kind" | "title" | "icon">): FlowNode => ({
  meta: "",
  sends: null,
  stages: [],
  state: null,
  badges: [],
  tile: null,
  emoji: null,
  appIcon: null,
  muted: false,
  closed: false,
  level: null,
  action: null,
  ...n,
});

const edgeOf = (from: string, to: string, line: FlowLine = "solid", label: string | null = null, animated = false, active = true): FlowEdge => ({
  id: `${from}>${to}`,
  from,
  to,
  line,
  active,
  animated: animated && line === "solid",
  label,
});

const mixRef = (m: Mix): FlowRef => ({ id: m.id, name: MIX_META[m.id].label, appearance: m.appearance, fallback: MIX_META[m.id].icon, mix: m.id });

function listenedMix(state: Pick<State, "mixes" | "listen">): Mix | null {
  return state.mixes.find((m) => m.id === state.listen) ?? null;
}

// "Personal", "Personal and Stream", "Personal, Chat and Stream".
export function joinNames(names: readonly string[]): string {
  if (names.length <= 1) return names.join("");
  return `${names.slice(0, -1).join(", ")} and ${names[names.length - 1]}`;
}

export function activeSends(channel: Channel, mixes: readonly Mix[]): Mix[] {
  return channel.muted ? [] : mixes.filter((m) => !channel.sends[m.id].muted && channel.sends[m.id].volume > 0);
}

// More clips than this collapse into one card, so a big library does not fill the column.
const MAX_SOUND_CARDS = 4;

function soundInputs(state: State, soundboard: Channel): { nodes: FlowNode[]; edges: FlowEdge[] } {
  const { sounds, playing } = state;
  const target = `ch:${soundboard.id}`;
  const level: LevelKey = { kind: "channel", id: soundboard.id };
  if (sounds.length === 0) {
    const empty = node({ id: "in:sounds", kind: "input", title: "No sounds", meta: "Add clips in the Soundboard", icon: "sound", level });
    return { nodes: [empty], edges: [edgeOf(empty.id, target, "dashed", "empty", false, false)] };
  }
  if (sounds.length > MAX_SOUND_CARDS) {
    const now = sounds.filter((s) => playing.includes(s.id)).length;
    const group = node({
      id: "in:sounds",
      kind: "input",
      title: `${sounds.length} sounds`,
      meta: `Plays on ${soundboard.name}`,
      icon: "sound",
      level,
      state: now > 0 ? "playing" : null,
      badges: now > 0 ? [{ text: `${now} playing`, tone: "ok" }] : [],
    });
    return { nodes: [group], edges: [edgeOf(group.id, target, "solid", null, now > 0)] };
  }
  const nodes = sounds.map((s) => {
    const on = playing.includes(s.id);
    return node({
      id: `snd:${s.id}`,
      kind: "sound",
      title: s.name,
      meta: `Plays on ${soundboard.name}`,
      emoji: s.emoji,
      icon: "sound",
      level,
      state: on ? "playing" : null,
      badges: on ? [{ text: "Playing", tone: "ok" }] : [],
    });
  });
  return { nodes, edges: nodes.map((n, i) => edgeOf(n.id, target, "solid", null, playing.includes(sounds[i]?.id ?? ""))) };
}

const pct = (v: number): string => `${volumePercent(v)}%`;

const NOISE_TONE: Record<Tone, BadgeTone> = { success: "ok", danger: "bad", info: "plain", warning: "plain", neutral: "plain" };

// The steps a channel goes through before its sends, in the order of its chain (ADR-0042). An effect that is off
// is left out, and so is a gain of 0 dB, and the whole card when none is left.
function channelStages(channel: Channel): FlowStage[] {
  return channel.effects.flatMap((effect): FlowStage[] => {
    if (!effect.enabled) return [];
    if (effect.kind === "gain") {
      if (!("db" in effect.params) || effect.params.db <= 0) return [];
      const text = paramText(effect.params);
      return [{ key: effect.id, kind: "gain", icon: "gain", title: "Gain", detail: text, badges: [{ text, tone: "ok" }] }];
    }
    const status = noiseStatus(effect);
    return [
      {
        key: effect.id,
        kind: "noiseSuppression",
        icon: "noise",
        title: "Noise suppression",
        detail: paramText(effect.params),
        badges: status ? [{ text: status.label, tone: NOISE_TONE[status.tone] }] : [],
      },
    ];
  });
}

const stageText = (s: FlowStage): string => `${s.title} ${[s.detail, ...s.badges.map((b) => b.text)].filter((t, i, all) => all.indexOf(t) === i).join(", ")}`;

export function buildAudioFlow(state: State): FlowModel {
  const { channels, mixes } = state;
  const visible = mixes.filter((m) => !m.hidden);
  const edges: FlowEdge[] = [];

  // A channel is flowing while its source is read; the soundboard while a clip plays.
  const flowing = (c: Channel | undefined): boolean => (c === undefined ? false : c.kind === "mic" ? state.mic.active : c.kind === "soundboard" ? state.playing.length > 0 : c.capture.active);
  const levelOf = (c: Channel | undefined): LevelKey | null => (c ? { kind: "channel", id: c.id } : null);

  const mic = state.devices.inputs.find((d) => d.uid === state.selection.micUid);
  const micChannel = channels.find((c) => c.kind === "mic");
  const systemChannel = channels.find((c) => c.kind === "system");
  const alertsChannel = channels.find((c) => c.kind === "alerts");
  const inputs: FlowNode[] = [
    node({
      id: "in:mic",
      kind: "input",
      title: state.selection.micUid === null ? "No microphone" : (mic?.name ?? "Unknown microphone"),
      meta: mic && !mic.present ? "Microphone, unplugged" : "Microphone",
      icon: "mic",
      level: levelOf(micChannel),
      badges: mic && !mic.present ? [{ text: "Unplugged", tone: "bad" }] : [],
    }),
    node({ id: "in:system", kind: "input", title: "All other audio", meta: "Everything else", icon: "system", level: levelOf(systemChannel) }),
  ];
  if (alertsChannel) {
    inputs.push(node({ id: "in:alerts", kind: "input", title: "Alert sounds", meta: "macOS sounds", icon: "alerts", level: levelOf(alertsChannel) }));
    edges.push(edgeOf("in:alerts", `ch:${alertsChannel.id}`, "solid", null, flowing(alertsChannel)));
  }
  if (micChannel) edges.push(edgeOf("in:mic", `ch:${micChannel.id}`, "solid", null, flowing(micChannel)));
  if (systemChannel) edges.push(edgeOf("in:system", `ch:${systemChannel.id}`, "solid", null, flowing(systemChannel)));

  const soundboard = channels.find((c) => c.kind === "soundboard");
  if (soundboard) {
    const sound = soundInputs(state, soundboard);
    inputs.push(...sound.nodes);
    edges.push(...sound.edges);
  }

  const order = (id: string | null): number => channels.findIndex((c) => c.id === id);
  const apps = buildApps(state.runningApps, state.overrides)
    .map((app) => ({ app, home: appHome(app, channels) }))
    .sort((a, b) => order(a.home) - order(b.home) || a.app.name.localeCompare(b.app.name));
  for (const { app, home } of apps) {
    const follows = app.channelId === null;
    const homeChannel = channels.find((c) => c.id === home);
    inputs.push(
      node({
        id: `app:${app.bundleId}`,
        kind: "app",
        title: app.name,
        meta: app.running ? "App" : "App, not running",
        icon: "app",
        appIcon: { bundleId: app.bundleId, version: app.iconVersion, dim: !app.running },
        badges: app.running ? [] : [{ text: "Not running", tone: "plain" }],
        muted: !app.running,
        closed: !app.running,
        level: levelOf(homeChannel),
      }),
    );
    if (home !== null) {
      const notes = [app.running ? null : "not running", follows ? "follows System" : null].filter((s) => s !== null);
      const quiet = follows || !app.running;
      edges.push(edgeOf(`app:${app.bundleId}`, `ch:${home}`, quiet ? "dotted" : "solid", notes.length > 0 ? notes.join(", ") : null, flowing(homeChannel), app.running));
    }
  }

  const channelNodes = channels.map((c) => {
    const on = activeSends(c, visible);
    for (const m of visible) {
      const send = c.sends[m.id];
      const off = c.muted || send.muted || send.volume <= 0;
      edges.push(edgeOf(`ch:${c.id}`, `mix:${m.id}`, off ? "dashed" : "solid", c.muted ? "channel muted" : send.muted ? "muted" : send.volume <= 0 ? "at 0%" : pct(send.volume), flowing(c), !off));
    }
    return node({
      id: `ch:${c.id}`,
      kind: "channel",
      title: c.name,
      meta: c.muted ? "Muted in all mixes" : `${on.length}/${visible.length} sends on`,
      badges: c.muted ? [{ text: "Muted", tone: "bad" }] : [],
      muted: c.muted,
      sends: visible.map((m) => ({ ref: mixRef(m), on: on.includes(m), muted: c.sends[m.id].muted })),
      tile: { appearance: c.appearance, fallback: CHANNEL_ICON[c.kind] },
      icon: "channels",
      level: levelOf(c),
      action: { type: "channel", channelId: c.id },
    });
  });

  // A channel with processing gets a card between its sources and itself: what fed the channel feeds the card.
  const chains = new Map<string, FlowNode>();
  for (const c of channels) {
    const stages = channelStages(c);
    if (stages.length === 0) continue;
    chains.set(
      c.id,
      node({
        id: `proc:${c.id}`,
        kind: "chain",
        title: `${c.name} processing`,
        stages,
        state: stages.map(stageText).join(", then "),
        icon: "processing",
        level: { kind: "effect", id: stages[stages.length - 1]?.key ?? c.id },
        action: { type: "channel", channelId: c.id },
      }),
    );
  }
  for (const [channelId, chain] of chains) {
    const into = `ch:${channelId}`;
    edges.forEach((e, i) => {
      if (e.to === into) edges[i] = { ...e, to: chain.id, id: `${e.from}>${chain.id}` };
    });
    edges.push(edgeOf(chain.id, into, "solid", null, flowing(channels.find((c) => c.id === channelId))));
  }

  const fedMixes = new Set(edges.filter((e) => e.animated && e.to.startsWith("mix:")).map((e) => e.to));
  const mixNodes = visible.map((m) => {
    const sends = edges.filter((e) => e.to === `mix:${m.id}` && e.line === "solid").length;
    return node({
      id: `mix:${m.id}`,
      kind: "mix",
      title: MIX_META[m.id].label,
      meta: m.muted ? "Muted" : `${plural(sends, "send")}, ${pct(m.volume)}`,
      state: m.muted ? "muted" : pct(m.volume),
      badges: m.muted ? [{ text: "Muted", tone: "bad" }] : [],
      tile: { appearance: m.appearance, fallback: MIX_META[m.id].icon },
      icon: "mixes",
      muted: m.muted,
      level: { kind: "mix", id: m.id },
      action: { type: "mix", mixId: m.id },
    });
  });
  const outputNodes = visible.map((m) => {
    // The personal output plays the listened mix, which may not be Personal.
    const feeder = m.id === "personal" ? listenedMix(state) : m;
    const out = `out:${m.id}`;
    const feed = (mix: Mix): FlowEdge => (mix.muted ? edgeOf(`mix:${mix.id}`, out, "dashed", "muted", false, false) : edgeOf(`mix:${mix.id}`, out, "solid", null, fedMixes.has(`mix:${mix.id}`)));
    if (m.id === "personal" && feeder?.id !== m.id) {
      edges.push(edgeOf("mix:personal", out, "dashed", "not heard", false, false));
      if (feeder && visible.some((v) => v.id === feeder.id)) edges.push(feed(feeder));
    } else if (feeder) {
      edges.push(feed(feeder));
    }
    return node({
      id: out,
      kind: "output",
      title: destinationText(m),
      meta: feeder ? `Fed by ${MIX_META[feeder.id].label}` : "Silent",
      icon: m.id === "personal" ? "speaker" : m.id === "chat" ? "virtualMic" : "stream",
      muted: feeder === null || feeder.muted,
      level: feeder ? { kind: "mix", id: feeder.id } : null,
    });
  });

  return {
    columns: [
      { id: "inputs", title: "Sources", noun: "source", icon: "inputs", nodes: inputs },
      ...(chains.size > 0
        ? [
            {
              id: "processing",
              title: "Processing",
              noun: "step",
              icon: "processing" as const,
              nodes: [...chains.values()],
              slots: channelNodes.map((n) => chains.get(n.id.slice("ch:".length)) ?? null),
            },
          ]
        : []),
      { id: "channels", title: "Channels", noun: "channel", icon: "channels", nodes: channelNodes },
      { id: "mixes", title: "Mixes", noun: "mix", icon: "levels", nodes: mixNodes },
      { id: "outputs", title: "Destinations", noun: "destination", icon: "destinations", nodes: outputNodes },
    ],
    edges,
    legend: [
      { line: "solid", text: "Send on" },
      { line: "dashed", text: "Send off or not in use" },
      { line: "dotted", text: "App not running or follows System" },
    ],
    hiddenMixes: mixes.filter((m) => m.hidden).map((m) => m.id),
  };
}

const SOURCE_LABEL: Record<SourceKindId, string> = {
  camera: "Camera",
  display: "Display",
  window: "Window",
  image: "Image",
  color: "Color",
};

function sourceBadge(status: string): FlowBadge {
  const tone: BadgeTone = status === "running" ? "ok" : status === "error" ? "bad" : "plain";
  return { text: status.charAt(0).toUpperCase() + status.slice(1), tone };
}

function iconVersionOf(state: State, bundleId: string): string | null {
  return state.runningApps.find((a) => a.bundleId === bundleId)?.iconVersion ?? null;
}

export function buildVideoFlow(state: State): FlowModel {
  const { video } = state;
  const edges: FlowEdge[] = [];

  const sources = video.sources.map((s) =>
    node({
      id: `src:${s.id}`,
      kind: "source",
      title: s.name,
      meta: SOURCE_LABEL[s.kind],
      state: s.status,
      badges: [sourceBadge(s.status)],
      icon: s.kind,
      appIcon: s.kind === "window" && s.settings.bundleId !== null ? { bundleId: s.settings.bundleId, version: iconVersionOf(state, s.settings.bundleId), dim: false } : null,
    }),
  );
  const scenes = video.scenes.map((scene) => {
    const live = scene.id === video.activeSceneId;
    for (const s of video.sources) {
      const layers = scene.layers.filter((l) => l.sourceId === s.id);
      if (layers.length === 0) continue;
      const shown = layers.some((l) => l.visible);
      edges.push(edgeOf(`src:${s.id}`, `scene:${scene.id}`, shown ? "solid" : "dashed", shown ? null : "hidden", live && shown, shown));
    }
    const hidden = scene.layers.filter((l) => !l.visible).length;
    return node({
      id: `scene:${scene.id}`,
      kind: "scene",
      title: scene.name,
      meta: `${plural(scene.layers.length, "layer")}${hidden > 0 ? `, ${hidden} hidden` : ""}`,
      state: live ? "live" : null,
      badges: live ? [{ text: "Live", tone: "live" }] : [],
      icon: "scene",
      action: { type: "scene", sceneId: scene.id },
    });
  });

  const { outputWindow } = video;
  const outputs = [
    node({
      id: "out:window",
      kind: "output",
      title: "Output window",
      meta: "Full-screen or capture target",
      badges: [{ text: outputWindow.open ? "Open" : "Closed", tone: outputWindow.open ? "ok" : "plain" }],
      icon: "output",
    }),
  ];
  const liveScene = video.scenes.find((s) => s.id === video.activeSceneId);
  if (liveScene) {
    edges.push(edgeOf(`scene:${liveScene.id}`, "out:window", outputWindow.open ? "solid" : "dashed", outputWindow.open ? null : "closed", outputWindow.open, outputWindow.open));
  }

  return {
    columns: [
      { id: "sources", title: "Sources", noun: "source", icon: "sources", nodes: sources },
      { id: "scenes", title: "Scenes", noun: "scene", icon: "scene", nodes: scenes },
      { id: "outputs", title: "Outputs", noun: "output", icon: "destinations", nodes: outputs },
    ],
    edges,
    legend: [
      { line: "solid", text: "Visible layer, or live scene to an output that is on" },
      { line: "dashed", text: "Layer is hidden, or the output is off" },
    ],
    hiddenMixes: [],
  };
}

export interface Point {
  x: number;
  y: number;
}

export interface Box {
  left: number;
  top: number;
  width: number;
  height: number;
}

export interface RectLike {
  left: number;
  top: number;
  width: number;
  height: number;
}

const MIN_PULL = 28;
const round1 = (v: number): number => Math.round(v * 10) / 10;

// Positions are relative to the diagram, so scrolling the page does not move the lines.
export function relativeBox(rect: RectLike, origin: RectLike): Box {
  return { left: rect.left - origin.left, top: rect.top - origin.top, width: rect.width, height: rect.height };
}

export function outPort(b: Box): Point {
  return { x: b.left + b.width, y: b.top + b.height / 2 };
}

export function inPort(b: Box): Point {
  return { x: b.left, y: b.top + b.height / 2 };
}

export function curvePath(a: Point, b: Point): string {
  const pull = Math.max(MIN_PULL, Math.abs(b.x - a.x) / 2);
  return `M ${round1(a.x)} ${round1(a.y)} C ${round1(a.x + pull)} ${round1(a.y)}, ${round1(b.x - pull)} ${round1(b.y)}, ${round1(b.x)} ${round1(b.y)}`;
}

export function edgePaths(edges: readonly FlowEdge[], boxes: ReadonlyMap<string, Box>): Map<string, string> {
  const paths = new Map<string, string>();
  for (const e of edges) {
    const from = boxes.get(e.from);
    const to = boxes.get(e.to);
    if (from && to) paths.set(e.id, curvePath(outPort(from), inPort(to)));
  }
  return paths;
}

export interface Highlight {
  nodes: Set<string>;
  edges: Set<string>;
}

export function pathOf(nodeId: string, edges: readonly FlowEdge[]): Highlight {
  const nodes = new Set<string>([nodeId]);
  const lit = new Set<string>();
  for (const dir of ["from", "to"] as const) {
    const other = dir === "from" ? "to" : "from";
    const queue = [nodeId];
    const seen = new Set<string>(queue);
    for (let id = queue.shift(); id !== undefined; id = queue.shift()) {
      for (const e of edges) {
        if (e[other] !== id) continue;
        lit.add(e.id);
        nodes.add(e[dir]);
        if (!seen.has(e[dir])) {
          seen.add(e[dir]);
          queue.push(e[dir]);
        }
      }
    }
  }
  return { nodes, edges: lit };
}

export const CLOSED_ID = "closed:apps";

export interface ClosedApps {
  id: string;
  label: string;
  expanded: boolean;
  nodes: FlowNode[];
}

/** What is on screen: closed apps folded away and only the edges worth drawing. */
export interface FlowView {
  columns: FlowColumn[];
  edges: FlowEdge[];
  legend: LegendItem[];
  /** Inactive edges left out, so the legend can say that some routes are not shown. */
  hiddenEdges: number;
  closed: ClosedApps | null;
}

// Active edges are always drawn; an inactive one only on the path of the selected card. The Sources column drops
// closed apps for one summary item, which lists them again once `closedOpen`.
export function viewOf(model: FlowModel, selectedId: string | null, closedOpen: boolean): FlowView {
  const closedNodes = model.columns.flatMap((c) => c.nodes).filter((n) => n.closed);
  const expanded = closedOpen || closedNodes.some((n) => n.id === selectedId);
  const closed: ClosedApps | null =
    closedNodes.length > 0 ? { id: CLOSED_ID, label: `${plural(closedNodes.length, "app")} closed`, expanded, nodes: expanded ? closedNodes : [] } : null;
  const columns = model.columns.map((c) => ({ ...c, nodes: c.nodes.filter((n) => !n.closed) }));
  const shown = new Set([...columns.flatMap((c) => c.nodes), ...(closed?.nodes ?? [])].map((n) => n.id));
  const lit = selectedId !== null ? pathOf(selectedId, model.edges).edges : new Set<string>();
  const edges = model.edges.filter((e) => shown.has(e.from) && shown.has(e.to) && (e.active || lit.has(e.id)));
  const lines = new Set(edges.map((e) => e.line));
  return {
    columns,
    edges,
    legend: model.legend.filter((item) => lines.has(item.line)),
    hiddenEdges: model.edges.length - edges.length,
    closed,
  };
}

export type NavKey = "ArrowUp" | "ArrowDown" | "ArrowLeft" | "ArrowRight" | "Home" | "End";

const NAV_KEYS: readonly string[] = ["ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight", "Home", "End"];

export const isNavKey = (key: string): key is NavKey => NAV_KEYS.includes(key);

// Up and down stay in the column, Home and End go to its ends. Left and right jump to the nearest card of the next
// non-empty column, a connected one first.
export function navigate(columns: readonly (readonly string[])[], from: string, key: NavKey, centerY: (id: string) => number, linked: ReadonlySet<string> = new Set()): string | null {
  const col = columns.findIndex((c) => c.includes(from));
  if (col < 0) return null;
  const ids = columns[col] ?? [];
  if (key === "Home" || key === "End") return (key === "Home" ? ids[0] : ids[ids.length - 1]) ?? null;
  if (key === "ArrowUp" || key === "ArrowDown") return ids[ids.indexOf(from) + (key === "ArrowUp" ? -1 : 1)] ?? null;
  const step = key === "ArrowLeft" ? -1 : 1;
  for (let i = col + step; i >= 0 && i < columns.length; i += step) {
    const target = columns[i] ?? [];
    if (target.length === 0) continue;
    const near = target.filter((id) => linked.has(id));
    const pool = near.length > 0 ? near : target;
    const y = centerY(from);
    return pool.reduce((best, id) => (Math.abs(centerY(id) - y) < Math.abs(centerY(best) - y) ? id : best));
  }
  return null;
}

// "80%" after a target, "(follows System)" for a dotted line, and nothing for plain lines.
function suffix(e: FlowEdge): string {
  if (e.label === null) return "";
  if (e.line === "dotted") return ` (${e.label})`;
  return e.line === "solid" ? ` ${e.label}` : "";
}

function chipText(other: FlowNode, e: FlowEdge): string {
  return e.line === "dashed" ? `${other.title} ${e.label ?? "off"}` : `${other.title}${suffix(e)}`;
}

export function describeNode(n: FlowNode, nodes: ReadonlyMap<string, FlowNode>, edges: readonly FlowEdge[]): string {
  const incoming = edges.filter((e) => e.to === n.id);
  const outgoing = edges.filter((e) => e.from === n.id);
  const list = (es: FlowEdge[], side: "from" | "to", dashed: boolean): string[] =>
    es
      .filter((e) => (e.line === "dashed") === dashed)
      .flatMap((e) => {
        const other = nodes.get(e[side]);
        return other ? [chipText(other, e)] : [];
      });
  const parts: string[] = [];
  const from = list(incoming, "from", false);
  const to = list(outgoing, "to", false);
  const off = [...list(incoming, "from", true), ...list(outgoing, "to", true)];
  if (from.length > 0) parts.push(`from ${from.join(", ")}`);
  if (to.length > 0) parts.push(`to ${to.join(", ")}`);
  if (off.length > 0) parts.push(off.join(", "));
  const head = `${n.title} ${n.kind}${n.state ? `, ${n.state}` : ""}`;
  return `${head}: ${parts.length > 0 ? parts.join("; ") : "no connections"}`;
}

export function nodeMap(model: FlowModel): Map<string, FlowNode> {
  return new Map(model.columns.flatMap((c) => c.nodes).map((n) => [n.id, n]));
}

export function linkedTo(id: string, edges: readonly FlowEdge[]): Set<string> {
  return new Set(edges.flatMap((e) => (e.from === id ? [e.to] : e.to === id ? [e.from] : [])));
}

export function factsOf(n: FlowNode, nodes: ReadonlyMap<string, FlowNode>, edges: readonly FlowEdge[]): string {
  const names = (side: "from" | "to"): string[] =>
    edges.flatMap((e) => {
      const other = nodes.get(e[side]);
      return e[side === "from" ? "to" : "from"] === n.id && e.line !== "dashed" && other ? [other.title] : [];
    });
  const from = names("from");
  const to = names("to");
  return [n.meta, from.length > 0 ? `from ${joinNames(from)}` : "", to.length > 0 ? `to ${joinNames(to)}` : ""].filter((s) => s !== "").join("; ");
}

export function audioTarget(n: FlowNode): AudioTarget | null {
  if (n.action?.type === "channel") return { channelId: n.action.channelId };
  if (n.action?.type === "mix") return { mixId: n.action.mixId };
  if (n.level?.kind === "channel") return { channelId: n.level.id };
  if (n.level?.kind === "mix") return { mixId: n.level.id as MixId };
  return null;
}
