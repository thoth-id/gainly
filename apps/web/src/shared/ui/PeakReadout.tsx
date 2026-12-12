import { useEffect, useRef, type ReactNode } from "react";
import { useCore } from "../../core/core.tsx";
import type { LevelKey, MeterBus } from "../../core/meterBus.ts";
import { peakHold, smoothLevel } from "../levels.ts";

type SendKey = Extract<LevelKey, { kind: "send" }>;

// Channel-like sources share one key per id; a send also needs its mix.
export function meterKey(kind: LevelKey["kind"], id: string, mix: SendKey["mix"] | undefined): LevelKey {
  if (mix !== undefined) return { kind: "send", id, mix };
  return kind === "mix" || kind === "denoised" || kind === "processed" ? { kind, id } : { kind: "channel", id };
}

// The held peak of the louder side, 0..1, on every meter frame. Returns the unsubscribe.
export function subscribePeak(bus: MeterBus, key: LevelKey, onPeak: (peak: number) => void): () => void {
  let l = 0;
  let r = 0;
  let held = { peak: 0, heldMs: 0 };
  return bus.subscribe(key, (tl, tr, dt) => {
    l = smoothLevel(l, tl, dt);
    r = smoothLevel(r, tr, dt);
    held = peakHold(held.peak, held.heldMs, Math.max(l, r), dt);
    onPeak(held.peak);
  });
}

interface PeakReadoutProps {
  source: LevelKey;
  format: (peak: number) => string;
  className?: string;
}

// The held peak as text, written straight to the DOM like the meter cells.
export function PeakReadout({ source, format, className }: PeakReadoutProps): ReactNode {
  const { meters } = useCore();
  const ref = useRef<HTMLSpanElement>(null);
  const { kind, id } = source;
  const mix = source.kind === "send" ? source.mix : undefined;
  useEffect(() => {
    let shown = "";
    return subscribePeak(meters, meterKey(kind, id, mix), (peak) => {
      const text = format(peak);
      if (text !== shown && ref.current) {
        ref.current.textContent = text;
        shown = text;
      }
    });
  }, [meters, kind, id, mix, format]);
  return (
    <span ref={ref} className={className} aria-hidden="true">
      {format(0)}
    </span>
  );
}
