import { SILENCE_DB, dbToLevel, type Meters, type MixId } from "@app/client";

type MeterKey =
  | { kind: "channel"; id: string }
  | { kind: "mix"; id: string }
  | { kind: "send"; id: string; mix: MixId }
  | { kind: "denoised"; id: string }
  | { kind: "processed"; id: string }
  | { kind: "sound"; id: string }
  | { kind: "limiter" };
export type LevelKey = Exclude<MeterKey, { kind: "sound" | "limiter" }>;
type MeterListener = (left: number, right: number, dtMs: number) => void;

// dBFS pair for a key; a channel or send the core has not reported reads as silence. The denoised key is the mic
// right after noise suppression, the processed key the mic after suppression, gain and limiter, whatever their id.
export function pickMeter(m: Meters, key: LevelKey): [number, number] {
  const pair =
    key.kind === "channel"
      ? m.channels[key.id]
      : key.kind === "send"
        ? m.sends?.[key.id]?.[key.mix]
        : key.kind === "denoised"
          ? m.micDenoised
          : key.kind === "processed"
            ? m.micProcessed
            : m.mixes[key.id as MixId];
  return pair ?? [SILENCE_DB, SILENCE_DB];
}

// How far the mic limiter pulled the level down, in dB; zero when the core sends none.
export function pickLimiterReduction(m: Meters): number {
  return m.micLimiterReductionDb ?? 0;
}

// How far into its clip a sound is, 0..1; a sound that is not playing reads as 0.
function pickSoundProgress(m: Meters, id: string): number {
  return m.sounds?.[id] ?? 0;
}

// Meters bypass React state: one rAF loop pushes levels straight to the DOM.
export class MeterBus {
  private latest: Meters | null = null;
  private listeners = new Map<number, { key: MeterKey; cb: MeterListener }>();
  private nextId = 1;
  private raf = 0;
  private lastTs = 0;

  set(meters: Meters | null): void {
    this.latest = meters;
  }

  subscribe(key: MeterKey, cb: MeterListener): () => void {
    const id = this.nextId++;
    this.listeners.set(id, { key, cb });
    if (this.listeners.size === 1) {
      this.lastTs = performance.now();
      this.raf = requestAnimationFrame(this.tick);
    }
    return () => {
      this.listeners.delete(id);
      if (this.listeners.size === 0) cancelAnimationFrame(this.raf);
    };
  }

  private read(key: MeterKey): [number, number] {
    const m = this.latest;
    if (!m) return [0, 0];
    if (key.kind === "sound") return [pickSoundProgress(m, key.id), 0];
    if (key.kind === "limiter") return [pickLimiterReduction(m), 0];
    const [left, right] = pickMeter(m, key);
    return [dbToLevel(left), dbToLevel(right)];
  }

  private tick = (ts: number): void => {
    const dt = ts - this.lastTs;
    this.lastTs = ts;
    for (const { key, cb } of this.listeners.values()) {
      const [l, r] = this.read(key);
      cb(l, r, dt);
    }
    this.raf = requestAnimationFrame(this.tick);
  };
}
