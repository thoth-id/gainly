import { Icon, type IconName } from "../../shared/ui/Icon.tsx";
import { useCallback, useEffect, useId, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { useAnnounce } from "../../shared/announce.tsx";
import { useCore } from "../../core/core.tsx";
import { captureState, channelCaptureTitle, micStatusTitle } from "../../shared/captureLogic.ts";
import {
  audioTarget,
  buildAudioFlow,
  buildVideoFlow,
  describeNode,
  edgePaths,
  factsOf,
  isNavKey,
  linkedTo,
  navigate,
  nodeMap,
  pathOf,
  peakText,
  relativeBox,
  viewOf,
  type ClosedApps,
  type FlowColumn,
  type FlowEdge,
  type FlowIcon,
  type FlowLine,
  type FlowNode,
  type FlowSend,
  type FlowStage,
  type FlowView,
  type Highlight,
  type NavKey,
} from "./flowLogic.ts";
import { GLYPH_ICON } from "@app/client";
import type { LevelKey } from "../../core/meterBus.ts";
import { MIX_META } from "../../shared/mixMeta.ts";
import { peakHold, smoothLevel } from "../../shared/levels.ts";
import { AppIcon } from "../../shared/ui/AppIcon.tsx";
import { useNavigate } from "../../app/navigation.tsx";
import { CaptureBadge } from "../../shared/ui/CaptureBadge.tsx";
import { Meter } from "../../shared/ui/Meter.tsx";
import { LimiterLamp } from "../noise/LimiterLamp.tsx";
import { Badge, type Tone } from "../../shared/ui/Badge.tsx";
import { Button } from "../../shared/ui/Button.tsx";
import { cx } from "../../shared/ui/cx.ts";
import { SegmentedControl } from "../../shared/ui/SegmentedControl.tsx";
import { Switch } from "../../shared/ui/Switch.tsx";
import { Toggle } from "../../shared/ui/Toggle.tsx";
import { ICON_MD } from "../../shared/sizes.ts";

type FlowKind = "audio" | "video";

const ICONS: Record<FlowIcon, IconName> = {
  mic: "mic",
  app: "web_asset",
  system: "desktop_windows",
  alerts: "notifications",
  sound: "graphic_eq",
  noise: "graphic_eq",
  gain: "volume_up",
  processing: "speed",
  inputs: "input",
  channels: "tune",
  levels: "graphic_eq",
  destinations: "output",
  mixes: "headphones",
  speaker: "speaker",
  virtualMic: "mic",
  stream: "sensors",
  camera: "photo_camera",
  display: "desktop_windows",
  window: "web_asset",
  image: "image",
  color: "palette",
  scene: "movie",
  sources: "layers",
  output: "screen_share",
};

const BADGE_TONE: Record<FlowNode["badges"][number]["tone"], Tone> = { ok: "success", bad: "danger", live: "danger", plain: "neutral" };

// Lines are told apart by style, never by color: solid is ink, dashed is the muted tone, dotted is ink.
const EDGE_TONE: Record<FlowLine, string> = { solid: "ink", dashed: "muted", dotted: "ink" };
const edgeClass = (line: FlowLine): string => `g-flow-edge g-flow-edge--${line} g-flow-tone--${EDGE_TONE[line]}`;

const KINDS: { value: FlowKind; label: string }[] = [
  { value: "audio", label: "Audio" },
  { value: "video", label: "Video" },
];

function useToggleSend(): (channelId: string, title: string, send: FlowSend) => void {
  const { send } = useCore();
  const announce = useAnnounce();
  return (channelId, title, { ref, on, muted }) => {
    const mix = ref.mix;
    if (mix === null) return;
    if (!on && !muted) void send({ type: "setVolume", channel: channelId, mix, volume: 1 });
    else void send({ type: "setMute", channel: channelId, mix, muted: on });
    announce(`${title} to ${ref.name} ${on ? "off" : "on"}`);
  };
}

interface CardContext {
  nodes: ReadonlyMap<string, FlowNode>;
  edges: readonly FlowEdge[];
  selectedId: string | null;
  select: (id: string) => void;
  highlight: Highlight | null;
  tabbableId: string;
  setActiveId: (id: string) => void;
  onArrow: (from: string, key: NavKey) => void;
  toggleClosed: () => void;
  register: (id: string, el: HTMLElement | null) => void;
}

function NodeIcon({ node }: { node: FlowNode }): ReactNode {
  let icon: ReactNode;
  if (node.appIcon) icon = <AppIcon bundleId={node.appIcon.bundleId} version={node.appIcon.version} size={ICON_MD} dim={node.appIcon.dim} />;
  else if (node.emoji) icon = <span className="flow-emoji">{node.emoji}</span>;
  else if (node.tile) icon = <Icon name={GLYPH_ICON[node.tile.appearance.icon ?? node.tile.fallback]} size={ICON_MD} />;
  else icon = <Icon name={ICONS[node.icon]} size={ICON_MD} />;
  return (
    <span className="flow-icon" aria-hidden="true">
      {icon}
    </span>
  );
}

function SendToggles({ channelId, title, sends, tabbable, onArrow }: { channelId: string; title: string; sends: FlowSend[]; tabbable: boolean; onArrow: (key: NavKey) => void }): ReactNode {
  const { online } = useCore();
  const toggle = useToggleSend();
  return (
    <div className="flow-sends" role="group" aria-label={`${title} sends`}>
      {sends.map((s) => (
        <Toggle
          key={s.ref.id}
          pressed={s.on}
          icon={GLYPH_ICON[s.ref.appearance.icon ?? s.ref.fallback]}
          aria-label={`Send ${title} to ${s.ref.name}`}
          title={`Send ${title} to ${s.ref.name}`}
          tabIndex={tabbable ? 0 : -1}
          disabled={!online}
          onKeyDown={(e) => {
            if (isNavKey(e.key)) {
              e.preventDefault();
              onArrow(e.key);
            }
          }}
          onChange={() => toggle(channelId, title, s)}
        />
      ))}
    </div>
  );
}

function Card({ node, cx: ctx }: { node: FlowNode; cx: CardContext }): ReactNode {
  const { meters } = useCore();
  const hl = ctx.highlight;
  const selected = ctx.selectedId === node.id;
  const tabbable = ctx.tabbableId === node.id;
  return (
    <div
      ref={(el) => ctx.register(node.id, el)}
      className={cx("flow-item", selected && "is-on", hl && !hl.nodes.has(node.id) && "is-dim", node.muted && "is-quiet")}
      onFocus={() => ctx.setActiveId(node.id)}
    >
      <button
        type="button"
        className="flow-node"
        data-flow-node={node.id}
        aria-pressed={selected}
        aria-label={describeNode(node, ctx.nodes, ctx.edges)}
        tabIndex={tabbable ? 0 : -1}
        onClick={() => ctx.select(node.id)}
        onKeyDown={(e: KeyboardEvent) => {
          if (isNavKey(e.key)) {
            e.preventDefault();
            ctx.onArrow(node.id, e.key);
          }
        }}
      >
        {node.stages.length === 0 && <NodeIcon node={node} />}
        <span className="flow-text">
          <span className="flow-title">{node.title}</span>
          {node.meta !== "" && <span className="caption flow-sub">{node.meta}</span>}
          {node.stages.length > 0 && (
            <span className="flow-stages">
              {node.stages.map((s, i) => (
                <span key={s.key} className="flow-stage">
                  <span className="flow-stage-no" aria-hidden="true">
                    {i + 1}
                  </span>
                  <Icon name={ICONS[s.icon]} />
                  <span className="flow-stage-name">
                    {s.title} <span className="caption">{s.detail}</span>
                  </span>
                  {s.key === "gain" && <LimiterLamp bus={meters} />}
                </span>
              ))}
            </span>
          )}
        </span>
      </button>
      {node.sends && node.action?.type === "channel" && (
        <SendToggles channelId={node.action.channelId} title={node.title} sends={node.sends} tabbable={tabbable} onArrow={(key) => ctx.onArrow(node.id, key)} />
      )}
    </div>
  );
}

function ClosedSummary({ closed, cx: ctx }: { closed: ClosedApps; cx: CardContext }): ReactNode {
  return (
    <div ref={(el) => ctx.register(closed.id, el)} className="flow-item flow-closed is-quiet" onFocus={() => ctx.setActiveId(closed.id)}>
      <button
        type="button"
        className="flow-node"
        data-flow-node={closed.id}
        aria-expanded={closed.expanded}
        tabIndex={ctx.tabbableId === closed.id ? 0 : -1}
        onClick={ctx.toggleClosed}
        onKeyDown={(e: KeyboardEvent) => {
          if (isNavKey(e.key)) {
            e.preventDefault();
            ctx.onArrow(closed.id, e.key);
          }
        }}
      >
        <span className="flow-icon" aria-hidden="true">
          <Icon name="keyboard_arrow_down" size={ICON_MD} />
        </span>
        <span className="flow-text">
          <span className="flow-title">{closed.label}</span>
        </span>
      </button>
    </div>
  );
}

function sameMap(a: ReadonlyMap<string, string>, b: ReadonlyMap<string, string>): boolean {
  if (a.size !== b.size) return false;
  for (const [k, v] of a) if (b.get(k) !== v) return false;
  return true;
}

function Graph({ view, cx: ctx, cards, onClear }: { view: FlowView; cx: CardContext; cards: Map<string, HTMLElement>; onClear: () => void }): ReactNode {
  const rootRef = useRef<HTMLDivElement>(null);
  const [paths, setPaths] = useState<ReadonlyMap<string, string>>(new Map());
  const headingId = useId();

  const measure = useCallback(() => {
    const root = rootRef.current;
    if (!root) return;
    const origin = root.getBoundingClientRect();
    const boxes = new Map([...cards].map(([id, el]) => [id, relativeBox(el.getBoundingClientRect(), origin)]));
    const next = edgePaths(view.edges, boxes);
    setPaths((prev) => (sameMap(prev, next) ? prev : next));
  }, [view.edges, cards]);

  const layoutKey = `${view.columns.map((c) => c.nodes.map((n) => n.id).join()).join("|")}|${view.closed?.nodes.length ?? "-"}`;

  useLayoutEffect(measure, [measure, layoutKey]);

  useEffect(() => {
    const root = rootRef.current;
    if (!root) return;
    const observer = new ResizeObserver(measure);
    observer.observe(root);
    for (const el of cards.values()) observer.observe(el);
    void document.fonts?.ready.then(measure);
    return () => observer.disconnect();
  }, [measure, cards, layoutKey]);

  const ordered = [...view.edges].sort((a, b) => Number(b.line !== "solid") - Number(a.line !== "solid"));
  const hl = ctx.highlight;
  const minWidth = view.columns.length * 200 + (view.columns.length - 1) * 40;
  return (
    <div className="g-flow-scroll g-scroll">
      <div
        ref={rootRef}
        className="g-flow-inner"
        style={{ minWidth }}
        onClick={(e) => {
          if (!(e.target as Element).closest(".flow-item")) onClear();
        }}
      >
        <svg className="g-flow-svg flow-lines" aria-hidden="true" focusable="false">
          {ordered.map((e) => {
            const d = paths.get(e.id);
            if (!d) return null;
            return (
              <g key={e.id} className={cx("g-flow-edgeg", hl && !hl.edges.has(e.id) && "is-dim")}>
                <path d={d} className={edgeClass(e.line)} />
                {e.animated && <path d={d} className={`g-flow-flow g-flow-tone--${EDGE_TONE[e.line]}`} />}
              </g>
            );
          })}
        </svg>
        <div className="g-flow-cols">
          {view.columns.map((col, i) => {
            if (col.slots) {
              const channels = view.columns[i + 1];
              return channels ? <ChannelRows key={col.id} processing={col} channels={channels} headingId={headingId} cx={ctx} /> : null;
            }
            if (view.columns[i - 1]?.slots) return null;
            return (
              <div key={col.id} role="group" aria-labelledby={`${headingId}-${col.id}`} className="g-flow-col">
                <div className="g-flow-colhead">
                  <Icon name={ICONS[col.icon]} />
                  <span id={`${headingId}-${col.id}`}>{col.title}</span>
                </div>
                <div className={cx("g-flow-colbody", col.id === view.columns[0]?.id && "is-start")}>
                  {col.nodes.map((n) => (
                    <Card key={n.id} node={n} cx={ctx} />
                  ))}
                  {i === 0 && view.closed && <ClosedSummary closed={view.closed} cx={ctx} />}
                  {i === 0 && view.closed?.nodes.map((n) => <Card key={n.id} node={n} cx={ctx} />)}
                </div>
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
}

// The processing and channels columns are one grid with a row per channel, so a card sits level with its channel.
function ChannelRows({ processing, channels, headingId, cx: ctx }: { processing: FlowColumn; channels: FlowColumn; headingId: string; cx: CardContext }): ReactNode {
  const slots = processing.slots ?? [];
  const firstRow = 3;
  return (
    <div className="flow-pair" style={{ gridTemplateRows: `auto 1fr repeat(${channels.nodes.length}, auto) 1fr` }}>
      {[
        { col: processing, index: 1 },
        { col: channels, index: 2 },
      ].map(({ col, index }) => (
        <div key={col.id} role="group" aria-labelledby={`${headingId}-${col.id}`} className="flow-pair-col">
          <div className="g-flow-colhead" style={{ gridColumn: index, gridRow: 1 }}>
            <Icon name={ICONS[col.icon]} />
            <span id={`${headingId}-${col.id}`}>{col.title}</span>
          </div>
          {channels.nodes.map((channel, row) => {
            const n = col === channels ? channel : (slots[row] ?? null);
            return n ? (
              <div key={n.id} className="flow-pair-cell" style={{ gridColumn: index, gridRow: firstRow + row }}>
                <Card node={n} cx={ctx} />
              </div>
            ) : null;
          })}
        </div>
      ))}
    </div>
  );
}

function Legend({ view }: { view: FlowView }): ReactNode {
  return (
    <ul className="g-flow-legend" aria-label="Line styles">
      {view.legend.map((item) => (
        <li key={item.text} className="g-flow-legenditem">
          <svg width="28" height="8" viewBox="0 0 28 8" aria-hidden="true" focusable="false">
            <path d="M0,4H28" className={edgeClass(item.line)} />
          </svg>
          <span>{item.text}</span>
        </li>
      ))}
      {view.hiddenEdges > 0 && <li className="flow-legend-hint">Select a card to see its unused routes</li>}
    </ul>
  );
}

// The highest recent level of either side, in dB, written straight to the DOM like the meter cells.
function PeakReadout({ source }: { source: LevelKey }): ReactNode {
  const { meters } = useCore();
  const ref = useRef<HTMLSpanElement>(null);
  const { kind, id } = source;
  const mix = source.kind === "send" ? source.mix : undefined;
  useEffect(() => {
    let l = 0;
    let r = 0;
    let held = { peak: 0, heldMs: 0 };
    let shown = "";
    const key: LevelKey = mix !== undefined ? { kind: "send", id, mix } : kind === "mix" || kind === "denoised" || kind === "processed" ? { kind, id } : { kind: "channel", id };
    return meters.subscribe(key, (tl, tr, dt) => {
      l = smoothLevel(l, tl, dt);
      r = smoothLevel(r, tr, dt);
      held = peakHold(held.peak, held.heldMs, Math.max(l, r), dt);
      const text = peakText(held.peak);
      if (text !== shown && ref.current) {
        ref.current.textContent = text;
        shown = text;
      }
    });
  }, [meters, kind, id, mix]);
  return (
    <span ref={ref} className="caption flow-peak" aria-hidden="true">
      {peakText(0)}
    </span>
  );
}

function LimiterOnGain({ stage }: { stage: FlowStage }): ReactNode {
  const { meters } = useCore();
  return stage.key === "gain" ? <LimiterLamp bus={meters} /> : null;
}

function ChannelSends({ node, channelId }: { node: FlowNode; channelId: string }): ReactNode {
  const { online } = useCore();
  const toggle = useToggleSend();
  if (!node.sends) return null;
  return (
    <div className="flow-section">
      <h3 className="flow-section-title">Sends</h3>
      {node.sends.map((s) => (
        <Switch key={s.ref.id} label={s.ref.name} checked={s.on} disabled={!online} onChange={() => toggle(channelId, node.title, s)} />
      ))}
    </div>
  );
}

function ChannelCapture({ channelId }: { channelId: string }): ReactNode {
  const { state } = useCore();
  const channel = state.channels.find((c) => c.id === channelId);
  if (!channel) return null;
  const mic = channel.kind === "mic" ? state.mic : null;
  const badge = mic ? captureState(mic.enabled, mic.active) : captureState(true, channel.capture.active);
  const reason = mic ? micStatusTitle(mic) : channelCaptureTitle(channel.kind, channel.capture);
  return (
    <div className="flow-section">
      <h3 className="flow-section-title">Capture</h3>
      <div className="flow-capture">
        <CaptureBadge state={badge} title={reason} />
        <span className="flow-reason">{reason}</span>
      </div>
    </div>
  );
}

function MixMute({ mixId }: { mixId: string }): ReactNode {
  const { state, online, send } = useCore();
  const mix = state.mixes.find((m) => m.id === mixId);
  if (!mix) return null;
  return (
    <div className="flow-section">
      <h3 className="flow-section-title">Mix</h3>
      <Switch label="Muted" checked={mix.muted} disabled={!online} onChange={(muted) => void send({ type: "setMixMute", mix: mix.id, muted })} />
    </div>
  );
}

function SceneLive({ sceneId }: { sceneId: string }): ReactNode {
  const { state, online, send } = useCore();
  const live = state.video.activeSceneId === sceneId;
  return (
    <div className="flow-section">
      <Button variant="primary" disabled={!online || live} onClick={() => void send({ type: "setActiveScene", scene: sceneId })}>
        {live ? "Live now" : "Take live"}
      </Button>
    </div>
  );
}

function Aside({ node, column, nodes, edges }: { node: FlowNode | null; column: FlowColumn | null; nodes: ReadonlyMap<string, FlowNode>; edges: readonly FlowEdge[] }): ReactNode {
  const { meters } = useCore();
  if (!node || !column) {
    return (
      <aside className="aside-panel flow-aside" aria-label="Selection">
        <p className="flow-hint">Select a card to see its level, sends and capture state. Press Escape to clear.</p>
      </aside>
    );
  }
  const { action, level } = node;
  const levelOwner = level ? nodes.get(`${level.kind === "channel" ? "ch" : "mix"}:${level.id}`) : undefined;
  return (
    <aside className="aside-panel flow-aside" aria-label="Selection">
      <div className="flow-section">
        <div className="caption flow-caption">Selected {column.noun}</div>
        <h2 className="g-h2 flow-name">{node.title}</h2>
        <div className="flow-facts">{factsOf(node, nodes, edges)}</div>
        {node.badges.length > 0 && (
          <div className="flow-badges">
            {node.badges.map((b) => (
              <Badge key={b.text} tone={BADGE_TONE[b.tone]} dot={b.tone === "live"}>
                {b.text}
              </Badge>
            ))}
          </div>
        )}
      </div>
      {node.stages.length > 0 && (
        <div className="flow-section">
          <h3 className="flow-section-title">Steps, in order</h3>
          <ol className="flow-steps">
            {node.stages.map((s) => (
              <li key={s.key} className="flow-step">
                <Icon name={ICONS[s.icon]} />
                <span>{s.title}</span>
                {s.badges.map((b) => (
                  <Badge key={b.text} tone={BADGE_TONE[b.tone]}>
                    {b.text}
                  </Badge>
                ))}
                <LimiterOnGain stage={s} />
              </li>
            ))}
          </ol>
        </div>
      )}
      {level && (
        <div className="flow-section">
          <div className="caption flow-caption">Level{levelOwner && levelOwner.id !== node.id ? ` on ${levelOwner.title}` : ""}</div>
          <Meter bus={meters} source={level} peak />
          <PeakReadout source={level} />
        </div>
      )}
      {action?.type === "channel" && (
        <>
          <ChannelSends node={node} channelId={action.channelId} />
          <ChannelCapture channelId={action.channelId} />
        </>
      )}
      {action?.type === "mix" && <MixMute mixId={action.mixId} />}
      {action?.type === "scene" && <SceneLive sceneId={action.sceneId} />}
    </aside>
  );
}

export function FlowView(): ReactNode {
  const { state, online, send } = useCore();
  const goTo = useNavigate();
  const announce = useAnnounce();
  const [kind, setKind] = useState<FlowKind>("audio");
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [activeId, setActiveId] = useState<string | null>(null);
  const [closedOpen, setClosedOpen] = useState(false);
  const cards = useRef(new Map<string, HTMLElement>()).current;

  const model = useMemo(() => (kind === "audio" ? buildAudioFlow(state) : buildVideoFlow(state)), [kind, state]);
  const nodes = useMemo(() => nodeMap(model), [model]);

  const register = useCallback(
    (id: string, el: HTMLElement | null) => {
      if (el) cards.set(id, el);
      else cards.delete(id);
    },
    [cards],
  );

  const view = useMemo(() => viewOf(model, selectedId, closedOpen), [model, selectedId, closedOpen]);

  const columnIds = view.columns.map((c, i) => (i === 0 && view.closed ? [...c.nodes.map((n) => n.id), view.closed.id, ...view.closed.nodes.map((n) => n.id)] : c.nodes.map((n) => n.id)));
  const visibleIds = columnIds.flat();
  const firstId = visibleIds[0] ?? "";
  const tabbableId = activeId !== null && visibleIds.includes(activeId) ? activeId : firstId;
  const selected = selectedId !== null ? (nodes.get(selectedId) ?? null) : null;
  const column = selected ? (model.columns.find((c) => c.nodes.some((n) => n.id === selected.id)) ?? null) : null;
  const highlight = selected ? pathOf(selected.id, model.edges) : null;
  const target = selected ? audioTarget(selected) : null;

  const clear = (): void => {
    if (selectedId === null) return;
    setSelectedId(null);
    announce("Selection cleared");
  };

  const toggleClosed = (): void => {
    if (view.closed?.expanded && selected?.closed) clear();
    setClosedOpen(!view.closed?.expanded);
  };

  const select = (id: string): void => {
    const node = nodes.get(id);
    if (selectedId === id || !node) {
      clear();
      return;
    }
    setSelectedId(id);
    announce(`Selected ${describeNode(node, nodes, model.edges)}`);
  };

  const onArrow = (from: string, key: NavKey): void => {
    const centerY = (id: string): number => {
      const r = cards.get(id)?.getBoundingClientRect();
      return r ? r.top + r.height / 2 : 0;
    };
    const next = navigate(columnIds, from, key, centerY, linkedTo(from, model.edges));
    if (next === null) return;
    setActiveId(next);
    cards.get(next)?.querySelector<HTMLElement>("[data-flow-node]")?.focus();
  };

  const ctx: CardContext = { nodes, edges: model.edges, selectedId, select, highlight, tabbableId, setActiveId, onArrow, toggleClosed, register };

  return (
    <div
      className="flow"
      onKeyDown={(e) => {
        if (e.key === "Escape" && selectedId !== null) {
          e.preventDefault();
          clear();
        }
      }}
    >
      <div className="flow-toolbar">
        <SegmentedControl
          label="Flow type"
          items={KINDS}
          value={kind}
          onChange={(value) => {
            setKind(value);
            setSelectedId(null);
            setActiveId(null);
            setClosedOpen(false);
          }}
        />
        <Button icon="tune" disabled={target === null} onClick={() => target && goTo("audio", target)}>
          Open in Audio
        </Button>
      </div>
      <div className="flow-layout">
        <section className="g-flow flow-graph" aria-label="Routing">
          <Graph view={view} cx={ctx} cards={cards} onClear={clear} />
          <Legend view={view} />
          {model.hiddenMixes.map((id) => (
            <p key={id} className="flow-note">
              {MIX_META[id].label} is hidden.
              <Button size="sm" disabled={!online} onClick={() => void send({ type: "setMixHidden", mix: id, hidden: false })}>
                Show {MIX_META[id].label}
              </Button>
            </p>
          ))}
        </section>
        <Aside node={selected} column={column} nodes={nodes} edges={model.edges} />
      </div>
    </div>
  );
}
