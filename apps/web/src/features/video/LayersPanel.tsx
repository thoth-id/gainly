import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import { useCore } from "../../core/core.tsx";
import { rateLimit, type RateLimited } from "../../shared/levels.ts";
import type { Crop, Fit, Layer, Rect, Scene, Source } from "@app/client";
import { clampRect, formatPercent, layerListOrder, layerMeta, parsePercent, shiftIndex, SOURCE_ICON } from "./videoLogic.ts";
import { AddSourceDialog, SelectField } from "./SourcesPanel.tsx";
import { reorderMenuItems } from "../../shared/reorderLogic.ts";
import { Menu, type MenuItem } from "../../shared/ui/Menu.tsx";
import { ReorderGrip } from "../../shared/ui/ReorderGrip.tsx";
import { Button } from "../../shared/ui/Button.tsx";
import { Icon } from "../../shared/ui/Icon.tsx";
import { Toggle } from "../../shared/ui/Toggle.tsx";
import { useReorder } from "../../shared/hooks/useReorder.ts";

function PercentField({
  label,
  value,
  disabled,
  onCommit,
}: {
  label: string;
  value: number;
  disabled: boolean;
  onCommit: (fraction: number) => void;
}): ReactNode {
  const [draft, setDraft] = useState<string | null>(null);
  const id = useId();
  return (
    <div className="g-field">
      <label className="g-label" htmlFor={id}>
        {label}
      </label>
      <input
        id={id}
        className="g-input"
        type="number"
        min={0}
        max={100}
        step={0.5}
        disabled={disabled}
        value={draft ?? formatPercent(value)}
        onChange={(e) => {
          setDraft(e.target.value);
          const parsed = parsePercent(e.target.value);
          if (parsed !== null) onCommit(parsed);
        }}
        onBlur={() => setDraft(null)}
      />
    </div>
  );
}

function OpacityField({ value, disabled, onCommit }: { value: number; disabled: boolean; onCommit: (v: number) => void }): ReactNode {
  const [drag, setDrag] = useState<number | null>(null);
  const limiter = useRef<RateLimited<number> | null>(null);
  const commitRef = useRef(onCommit);
  commitRef.current = onCommit;

  useEffect(() => {
    const rl = rateLimit<number>(50, (v) => commitRef.current(v));
    limiter.current = rl;
    return () => rl.cancel();
  }, []);

  const finish = (): void => {
    limiter.current?.flush();
    setDrag(null);
  };

  const shown = drag ?? value;
  const id = useId();
  return (
    <div className="g-field num-wide">
      <label className="g-label" htmlFor={id}>
        Opacity <span className="caption">{Math.round(shown * 100)}%</span>
      </label>
      <input
        id={id}
        type="range"
        min={0}
        max={1}
        step={0.01}
        disabled={disabled}
        value={shown}
        onChange={(e) => {
          const v = Number(e.target.value);
          setDrag(v);
          limiter.current?.push(v);
        }}
        onPointerUp={finish}
        onKeyUp={finish}
        onBlur={finish}
      />
    </div>
  );
}

function LayerDetails({ scene, layer }: { scene: Scene; layer: Layer }): ReactNode {
  const { online, send } = useCore();
  const disabled = !online;
  const update = (patch: { rect?: Rect; crop?: Crop; fit?: Fit; opacity?: number }): void =>
    void send({ type: "updateLayer", scene: scene.id, layer: layer.id, ...patch });
  const rectKeys = [
    ["x", "X %"],
    ["y", "Y %"],
    ["w", "Width %"],
    ["h", "Height %"],
  ] as const;
  const cropKeys = [
    ["left", "Left %"],
    ["top", "Top %"],
    ["right", "Right %"],
    ["bottom", "Bottom %"],
  ] as const;

  return (
    <div className="layer-details">
      <h3 className="g-label">Position</h3>
      <div className="num-grid">
        {rectKeys.map(([key, label]) => (
          <PercentField
            key={key}
            label={label}
            value={layer.rect[key]}
            disabled={disabled}
            onCommit={(v) => update({ rect: clampRect({ ...layer.rect, [key]: v }) })}
          />
        ))}
      </div>
      <h3 className="g-label">Crop</h3>
      <div className="num-grid">
        {cropKeys.map(([key, label]) => (
          <PercentField
            key={key}
            label={label}
            value={layer.crop[key]}
            disabled={disabled}
            onCommit={(v) => update({ crop: { ...layer.crop, [key]: v } })}
          />
        ))}
      </div>
      <div className="num-grid">
        <SelectField label="Fit" disabled={disabled} value={layer.fit} onChange={(fit) => update({ fit: fit as Fit })}>
          <option value="cover">Cover</option>
          <option value="contain">Contain</option>
          <option value="stretch">Stretch</option>
        </SelectField>
        <OpacityField value={layer.opacity} disabled={disabled} onCommit={(opacity) => update({ opacity })} />
      </div>
    </div>
  );
}

interface Props {
  scene: Scene;
  selectedId: string | null;
  onSelect: (layerId: string | null) => void;
}

export function LayersPanel({ scene, selectedId, onSelect }: Props): ReactNode {
  const { state, online, send } = useCore();
  const { sources } = state.video;
  const [adding, setAdding] = useState(false);
  const sourceOf = (layer: Layer): Source | undefined => sources.find((s) => s.id === layer.sourceId);
  const sourceName = (layer: Layer): string => sourceOf(layer)?.name ?? "Missing source";
  const selected = scene.layers.find((l) => l.id === selectedId);
  const shownLayers = layerListOrder(scene.layers);
  const reorder = useReorder({
    count: scene.layers.length,
    axis: "y",
    disabled: !online,
    name: (i) => (shownLayers[i] ? sourceName(shownLayers[i]) : "Layer"),
    onMove: (from, to) => {
      const layer = shownLayers[from];
      if (layer) void send({ type: "moveLayer", scene: scene.id, layer: layer.id, index: scene.layers.length - 1 - to });
    },
  });

  return (
    <section className="video-layers" aria-labelledby="layers-h">
      <div className="video-colhead">
        <h2 className="g-h3" id="layers-h">
          Layers <span className="caption">{scene.name}</span>
        </h2>
        <Button size="sm" icon="add" disabled={!online} onClick={() => setAdding(true)}>
          Add source
        </Button>
      </div>
      {scene.layers.length === 0 && <p className="video-empty">No layers. Add a source to show it in this scene.</p>}
      <ul ref={reorder.listRef}>
        {shownLayers.map((layer, position) => {
          const index = scene.layers.indexOf(layer);
          const source = sourceOf(layer);
          const name = sourceName(layer);
          const toTop = shiftIndex(index, scene.layers.length, 1);
          const toBottom = shiftIndex(index, scene.layers.length, -1);
          const items: MenuItem[] = [
            { label: "Edit position and crop", icon: "tune", onSelect: () => onSelect(layer.id) },
            ...reorderMenuItems(toTop, toBottom, (to) => void send({ type: "moveLayer", scene: scene.id, layer: layer.id, index: to }), "stack"),
            { kind: "separator" },
            {
              label: "Remove layer",
              icon: "delete",
              danger: true,
              onSelect: () => void send({ type: "removeLayer", scene: scene.id, layer: layer.id }),
            },
          ];
          return (
            <li key={layer.id} className="video-row" data-selected={layer.id === selectedId} {...reorder.itemAttrs(position)}>
              <ReorderGrip name={name} props={reorder.gripProps(position)} />
              <Icon name={source ? SOURCE_ICON[source.kind] : "block"} />
              <button type="button" className="video-pick" aria-pressed={layer.id === selectedId} onClick={() => onSelect(layer.id)}>
                <span className="truncate video-name">{name}</span>
                <span className="caption">{layerMeta(source, state.video)}</span>
              </button>
              <Toggle
                icon={layer.visible ? "visibility" : "visibility_off"}
                aria-label={`Show ${name}`}
                pressed={layer.visible}
                disabled={!online}
                onChange={(visible) => void send({ type: "updateLayer", scene: scene.id, layer: layer.id, visible })}
              />
              <Menu label={`Options for layer ${name}`} items={items} disabled={!online} />
            </li>
          );
        })}
      </ul>
      {selected && <LayerDetails key={selected.id} scene={scene} layer={selected} />}
      {adding && <AddSourceDialog scene={scene} onClose={() => setAdding(false)} />}
    </section>
  );
}
