import { useEffect, useRef, type ReactNode, type RefObject } from "react";
import { dbToLevel } from "@app/client";
import { peakHold, smoothLevel } from "../levels.ts";
import type { LevelKey, MeterBus } from "../../core/meterBus.ts";

interface MeterProps {
  bus: MeterBus;
  source: LevelKey;
  className?: string;
  title?: string;
  orientation?: "horizontal" | "vertical";
  peak?: boolean;
}

const CELLS = 24;
// Grid's zones: cells above -12 dB are warning, above -3 dB danger.
const WARN_FROM = Math.floor(dbToLevel(-12) * CELLS);
const CLIP_FROM = Math.floor(dbToLevel(-3) * CELLS);
const ZONES: ("" | "warn" | "clip")[] = Array.from({ length: CELLS }, (_, i) => (i >= CLIP_FROM ? "clip" : i >= WARN_FROM ? "warn" : ""));

const cell = (level: number): number => Math.ceil(level * CELLS - 1e-9);

interface ChannelDraw {
  lit: number;
  peakCell: number;
  hold: { peak: number; heldMs: number };
}

// Decorative: levels are never announced. Like Grid's meter, each channel is a row of real cells, so a lit cell is
// always whole; a frame only toggles the cells whose state changed.
export function Meter({ bus, source, className, title, orientation = "horizontal", peak = false }: MeterProps): ReactNode {
  const left = useRef<HTMLDivElement>(null);
  const right = useRef<HTMLDivElement>(null);
  const { kind, id } = source;
  const mix = source.kind === "send" ? source.mix : undefined;

  useEffect(() => {
    let l = 0;
    let r = 0;
    const sides: { left: ChannelDraw; right: ChannelDraw } = {
      left: { lit: 0, peakCell: -1, hold: { peak: 0, heldMs: 0 } },
      right: { lit: 0, peakCell: -1, hold: { peak: 0, heldMs: 0 } },
    };
    const key: LevelKey = mix !== undefined ? { kind: "send", id, mix } : kind === "mix" || kind === "denoised" || kind === "processed" ? { kind, id } : { kind: "channel", id };
    const draw = (el: HTMLDivElement | null, level: number, side: ChannelDraw, dt: number): void => {
      if (!el) return;
      const cells = el.children;
      const lit = cell(level);
      for (let i = Math.min(lit, side.lit); i < Math.max(lit, side.lit); i++) cells[i]?.classList.toggle("on", i < lit);
      side.lit = lit;
      if (!peak) return;
      side.hold = peakHold(side.hold.peak, side.hold.heldMs, level, dt);
      const peakCell = side.hold.peak > level ? cell(side.hold.peak) - 1 : -1;
      if (peakCell === side.peakCell) return;
      if (side.peakCell >= 0) cells[side.peakCell]?.classList.remove("peak");
      if (peakCell >= 0) cells[peakCell]?.classList.add("peak");
      side.peakCell = peakCell;
    };
    return bus.subscribe(key, (tl, tr, dt) => {
      l = smoothLevel(l, tl, dt);
      r = smoothLevel(r, tr, dt);
      draw(left.current, l, sides.left, dt);
      draw(right.current, r, sides.right, dt);
    });
  }, [bus, kind, id, mix, peak]);

  return (
    <div className={className ? `meter ${className}` : "meter"} data-orientation={orientation} title={title} aria-hidden="true">
      <MeterChannel channelRef={left} />
      <MeterChannel channelRef={right} />
    </div>
  );
}

function MeterChannel({ channelRef }: { channelRef: RefObject<HTMLDivElement | null> }): ReactNode {
  return (
    <div className="meter-ch" ref={channelRef}>
      {ZONES.map((zone, i) => (
        <i key={i} data-zone={zone || undefined} />
      ))}
    </div>
  );
}
