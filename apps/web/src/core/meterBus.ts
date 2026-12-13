import { SILENCE_DB, dbToLevel, type Meters, type MixId } from "@app/client";

type MeterKey =
  | { kind: "channel"; id: string }
  | { kind: "mix"; id: string }
  | { kind: "send"; id: string; mix: MixId }
  | { kind: "effect"; id: string }
  | { kind: "sound"; id: string }
  | { kind: "limiter"; id: string };
export type LevelKey = Exclude<MeterKey, { kind: "sound" | "limiter" }>;
type MeterListener = (left: number, right: number, dtMs: number) => void;

// dBFS pair for a key; a channel or send the core has not reported reads as silence. The effect key is the output
// peak of one effect of a channel chain (ADR-0042), by effect id.
export function pickMeter(m: Meters, key: LevelKey): [number, number] {
  const pair =
    key.kind === "channel"
      ? m.channels[key.id]
      : key.kind === "send"
        ? m.sends?.[key.id]?.[key.mix]
        : key.kind === "effect"
          ? m.effects[key.id]?.peak
          : m.mixes[key.id as MixId];
  return pair ?? [SILENCE_DB, SILENCE_DB];
}

// How far the limiter of a gain effect pulled the level down, in dB; zero when the core sends none.
export function pickLimiterReduction(m: Meters, effectId: string): number {
  return m.effects[effectId]?.limiterReductionDb ?? 0;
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
    if (key.kind === "limiter") return [pickLimiterReduction(m, key.id), 0];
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
