import { useEffect, useRef, useState, type CSSProperties, type KeyboardEvent, type PointerEvent, type ReactNode } from "react";
import { useCore } from "../../core/core.tsx";
import { rateLimit, type RateLimited } from "../../shared/levels.ts";
import type { Layer, Rect, Scene } from "@app/client";
import { HANDLES, moveRect, nudgeRect, resizeRect, type Handle } from "./videoLogic.ts";
import { usePreview } from "./usePreview.ts";

const SEND_INTERVAL_MS = 50;

interface Drag {
  layerId: string;
  handle: Handle | "move";
  start: Rect;
  x0: number;
  y0: number;
  rect: Rect;
}

interface Update {
  scene: string;
  layer: string;
  rect: Rect;
}

interface Props {
  scene: Scene;
  showPreview: boolean;
  selectedId: string | null;
  onSelect: (layerId: string) => void;
  sourceName: (layer: Layer) => string;
}

type RatioStyle = CSSProperties & { "--ar": number };

function ratioVar(ratio: number): RatioStyle {
  return { "--ar": ratio };
}

const ARROWS: Record<string, [number, number]> = {
  ArrowLeft: [-1, 0],
  ArrowRight: [1, 0],
  ArrowUp: [0, -1],
  ArrowDown: [0, 1],
};

// Mounted only while the preview is on, so the frame polling stops when it is hidden.
function PreviewImage(): ReactNode {
  const url = usePreview();
  return url ? (
    <img className="stage-img" src={url} alt="Live preview of the active scene" draggable={false} />
  ) : (
    <div className="stage-empty">No preview frame</div>
  );
}

export function PreviewCanvas({ scene, showPreview, selectedId, onSelect, sourceName }: Props): ReactNode {
  const { state, online, send } = useCore();
  const { canvas, activeSceneId, enabled } = state.video;
  const [drag, setDrag] = useState<Drag | null>(null);
  const boxRef = useRef<HTMLDivElement>(null);
  const limiter = useRef<RateLimited<Update> | null>(null);
  const sendRef = useRef(send);
  sendRef.current = send;

  useEffect(() => {
    const rl = rateLimit<Update>(SEND_INTERVAL_MS, (u) => void sendRef.current({ type: "updateLayer", ...u }));
    limiter.current = rl;
    return () => rl.cancel();
  }, []);

  const begin = (e: PointerEvent<HTMLElement>, layer: Layer, handle: Handle | "move"): void => {
    if (!online || e.button !== 0) return;
    e.stopPropagation();
    e.currentTarget.setPointerCapture(e.pointerId);
    onSelect(layer.id);
    setDrag({ layerId: layer.id, handle, start: layer.rect, x0: e.clientX, y0: e.clientY, rect: layer.rect });
  };

  const track = (e: PointerEvent<HTMLElement>): Drag | null => {
    const box = boxRef.current;
    if (!drag || !box) return null;
    const bounds = box.getBoundingClientRect();
    const dx = (e.clientX - drag.x0) / bounds.width;
    const dy = (e.clientY - drag.y0) / bounds.height;
    const rect = drag.handle === "move" ? moveRect(drag.start, dx, dy) : resizeRect(drag.start, drag.handle, dx, dy);
    return { ...drag, rect };
  };

  const onMove = (e: PointerEvent<HTMLElement>): void => {
    const next = track(e);
    if (!next) return;
    setDrag(next);
    limiter.current?.push({ scene: scene.id, layer: next.layerId, rect: next.rect });
  };

  const onEnd = (e: PointerEvent<HTMLElement>): void => {
    const next = track(e);
    if (!next) return;
    limiter.current?.push({ scene: scene.id, layer: next.layerId, rect: next.rect });
    limiter.current?.flush();
    setDrag(null);
  };

  const onKeyDown = (e: KeyboardEvent<HTMLElement>, layer: Layer): void => {
    const arrow = ARROWS[e.key];
    if (!arrow || !online) return;
    e.preventDefault();
    const step = e.altKey ? 0.1 : 0.01;
    const rect = nudgeRect(layer.rect, arrow[0] * step, arrow[1] * step, e.shiftKey);
    void send({ type: "updateLayer", scene: scene.id, layer: layer.id, rect });
  };

  return (
    <div className="stage">
      <div
        className="stage-box"
        ref={boxRef}
        style={{ aspectRatio: `${canvas.width} / ${canvas.height}`, ...ratioVar(canvas.width / canvas.height) }}
        onPointerMove={onMove}
        onPointerUp={onEnd}
        onPointerCancel={onEnd}
      >
        {!showPreview ? (
          <div className="stage-empty">Preview is hidden</div>
        ) : enabled ? (
          <PreviewImage />
        ) : (
          <div className="stage-empty">Video is switched off</div>
        )}
        {scene.layers.map((layer) => {
          if (!layer.visible) return null;
          const selected = layer.id === selectedId;
          const rect = drag?.layerId === layer.id ? drag.rect : layer.rect;
          return (
            <div
              key={layer.id}
              className={`stage-layer${selected ? " selected" : ""}`}
              style={{
                left: `${rect.x * 100}%`,
                top: `${rect.y * 100}%`,
                width: `${rect.w * 100}%`,
                height: `${rect.h * 100}%`,
              }}
              tabIndex={0}
              role="button"
              aria-pressed={selected}
              aria-label={`${sourceName(layer)} layer. Arrow keys move, Shift plus arrows resize, Alt for larger steps`}
              onPointerDown={(e) => begin(e, layer, "move")}
              onFocus={() => onSelect(layer.id)}
              onKeyDown={(e) => onKeyDown(e, layer)}
            >
              {selected &&
                HANDLES.map((h) => (
                  <span key={h} className={`handle ${h}`} onPointerDown={(e) => begin(e, layer, h)} />
                ))}
            </div>
          );
        })}
      </div>
      {scene.id !== activeSceneId && (
        <p className="muted stage-note">The preview shows the active scene. Boxes show the layers of {scene.name}.</p>
      )}
    </div>
  );
}
