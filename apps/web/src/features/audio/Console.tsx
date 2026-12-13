import { useLayoutEffect, useRef, useState, type CSSProperties, type ReactNode, type RefObject } from "react";
import { useAnnounce } from "../../shared/announce.tsx";
import { useCore } from "../../core/core.tsx";
import { matrixColumns, matrixFits, type MatrixLayout } from "./layout.ts";
import { listenAnnouncement, nextListen } from "./listenLogic.ts";
import { nextControlStyle } from "./controlStyle.ts";
import { appHome, buildApps, groupApps, overrideTarget, type AppItem } from "./routing.ts";
import type { AudioTarget } from "./target.ts";
import { useShortcut } from "../../shared/hooks/useShortcuts.ts";
import { useReorder } from "../../shared/hooks/useReorder.ts";
import { useViewPayload } from "../../app/navigation.tsx";
import { AppsDialog } from "./AppsDialog.tsx";
import { useAudioUi } from "./AudioUi.tsx";
import { ChannelRow } from "./ChannelRow.tsx";
import { DeviceSelects } from "./DeviceSelects.tsx";
import { ListenTo } from "./ListenTo.tsx";
import { EffectDragProvider } from "../effects/EffectDrag.tsx";
import { EffectsPalette } from "../effects/EffectsPalette.tsx";
import { HiddenMixHeader, MixHeader, MixMaster } from "./MixColumn.tsx";
import { VolumeKeys } from "./VolumeKeys.tsx";
import { Alert } from "../../shared/ui/Alert.tsx";

const SLIDER = "input[type=range], [role=slider]";

type MatrixStyle = CSSProperties & { "--cols": string };

function useMatrixLayout(ref: RefObject<HTMLElement | null>, visibleMixes: number, hiddenMixes: number): MatrixLayout {
  const [layout, setLayout] = useState<MatrixLayout>("grid");
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const measure = (): void => {
      const rem = parseFloat(getComputedStyle(document.documentElement).fontSize) || 16;
      setLayout(matrixFits(el.clientWidth, visibleMixes, hiddenMixes, rem) ? "grid" : "stacked");
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    return () => observer.disconnect();
  }, [ref, visibleMixes, hiddenMixes]);
  return layout;
}

export function Console(): ReactNode {
  const { state, online, send } = useCore();
  const announce = useAnnounce();
  const ref = useRef<HTMLDivElement>(null);
  const { controlStyle, setControlStyle, apps: appsOpen, openApps, closeApps } = useAudioUi();
  const visibleMixes = state.mixes.filter((m) => !m.hidden);
  const layout = useMatrixLayout(ref, visibleMixes.length, state.mixes.length - visibleMixes.length);
  const [editing, setEditing] = useState<string | null>(null);
  const reorder = useReorder({
    count: state.channels.length,
    axis: "y",
    disabled: !online,
    name: (i) => state.channels[i]?.name ?? "Channel",
    onMove: (from, to) => {
      const channel = state.channels[from];
      if (channel) void send({ type: "moveChannel", channel: channel.id, index: to });
    },
  });

  const apps = buildApps(state.runningApps, state.overrides);
  const { byChannel } = groupApps(apps, state.channels);

  const route = (app: AppItem, channelId: string): void => {
    if (appHome(app, state.channels) === channelId) return;
    void send({ type: "setOverride", bundleId: app.bundleId, appName: app.name, channel: overrideTarget(channelId, state.channels) });
    const name = state.channels.find((c) => c.id === channelId)?.name ?? "channel";
    announce(`${app.name} moved to ${name}`);
  };

  useViewPayload<AudioTarget>("audio", (target) => {
    const selector = "channelId" in target ? `[data-strip][data-channel-id="${CSS.escape(target.channelId)}"]` : `[data-strip][data-mix="${target.mixId}"]`;
    const strip = document.querySelector<HTMLElement>(selector);
    strip?.focus();
    strip?.scrollIntoView({ block: "nearest", inline: "nearest" });
  });
  useShortcut("toggleControls", () => {
    const next = nextControlStyle(controlStyle);
    setControlStyle(next);
    announce(next === "knobs" ? "Knobs" : "Faders");
  });
  useShortcut("toggleMute", () => {
    const cell = document.activeElement?.closest<HTMLElement>("[data-mix-cell]");
    cell?.querySelector<HTMLButtonElement>("button[data-mute]")?.click();
  });
  useShortcut("cycleListen", () => {
    const next = nextListen(state.listen);
    void send({ type: "setListen", listen: next });
    announce(listenAnnouncement(next));
  });
  useShortcut("focusStrip", (digit) => {
    const row = digit === null ? undefined : document.querySelectorAll<HTMLElement>("[data-strip][data-channel-id]")[digit - 1];
    (row?.querySelector<HTMLElement>(`${SLIDER}:not(:disabled):not([aria-disabled=true])`) ?? row)?.focus();
  });
  const stepMix = (delta: number): void => {
    const active = document.activeElement;
    const row = active?.closest<HTMLElement>("[role=row]");
    if (!row) return;
    const cells = [...row.querySelectorAll<HTMLElement>("[data-mix-cell]")];
    const index = cells.findIndex((c) => c.contains(active));
    cells[Math.min(cells.length - 1, Math.max(0, index + delta))]?.querySelector<HTMLElement>(SLIDER)?.focus();
  };
  useShortcut("addEffect", () => {
    const id = document.activeElement?.closest<HTMLElement>("[data-channel-id]")?.dataset["channelId"];
    const add = id === undefined ? null : document.querySelector<HTMLButtonElement>(`[data-strip][data-channel-id="${CSS.escape(id)}"] button.mx-options`);
    if (!add) return false;
    add.click();
  });
  useShortcut("prevMix", () => stepMix(-1));
  useShortcut("nextMix", () => stepMix(1));

  const { engine } = state;
  const problem = !engine.driverInstalled
    ? "The virtual audio devices were not found. Install the driver and restart the core to route audio."
    : engine.message;
  const style: MatrixStyle = { "--cols": matrixColumns(state.mixes.map((m) => m.hidden)) };

  return (
    <EffectDragProvider>
      {problem && <Alert tone="warning">{problem}</Alert>}
      <div className="matrix-page" ref={ref} data-layout={layout} data-controls={controlStyle}>
        <EffectsPalette />
        <div role="table" aria-label="Sends" className="matrix" style={style}>
          <div role="rowgroup">
            <div role="row" className="mx-row mx-surface mx-headrow">
              <div role="columnheader" className="mx-cell mx-channel-head">
                <span className="mx-caption">Channel</span>
              </div>
              {state.mixes.map((m) =>
                m.hidden ? <HiddenMixHeader key={m.id} mix={m} /> : <MixHeader key={m.id} mix={m} canHide={visibleMixes.length > 1} dial={state.dialMix === m.id} />,
              )}
            </div>
          </div>
          <ul role="rowgroup" className="matrix-rows" aria-label="Channels" ref={reorder.listRef}>
            {state.channels.map((c, i) => (
              <ChannelRow
                key={c.id}
                channel={c}
                index={i}
                count={state.channels.length}
                controls={controlStyle}
                layout={layout}
                apps={byChannel.get(c.id) ?? []}
                itemAttrs={reorder.itemAttrs(i)}
                gripProps={reorder.gripProps(i)}
                onOpenApps={openApps}
                editing={editing === c.id}
                onEdit={(open) => setEditing(open ? c.id : null)}
              />
            ))}
          </ul>
          <div role="rowgroup">
            <div role="row" className="mx-row mx-surface mx-footrow">
              <div role="rowheader" className="mx-cell mx-master-head">
                <span className="mx-title">Mix master</span>
                <span className="mx-caption">What each destination receives</span>
              </div>
              {state.mixes.map((m) => (m.hidden ? <div key={m.id} role="cell" className="mx-cell mx-hidden-cell" /> : <MixMaster key={m.id} mix={m} controls={controlStyle} />))}
            </div>
          </div>
        </div>
        <section aria-label="Headphones, keys and devices" className="matrix-panel">
          <div className="mx-cell mx-panel-cell">
            <ListenTo state={state} />
          </div>
          <div className="mx-cell mx-panel-cell">
            <VolumeKeys state={state} />
          </div>
          <div className="mx-cell mx-panel-cell">
            <DeviceSelects />
          </div>
        </section>
      </div>
      {appsOpen && <AppsDialog apps={apps} channels={state.channels} focusChannel={appsOpen.channelId} onRoute={route} onClose={closeApps} />}
    </EffectDragProvider>
  );
}
