import { METER_FLOOR_DB, SILENCE_DB } from "@app/client";

export function clamp01(v: number): number {
  return v < 0 ? 0 : v > 1 ? 1 : v;
}

// Same taper as the core's fader law: linear in dB from -60 at the bottom to 0 at the top,
// and a true silence at 0. Used by the mock to produce post-fader levels.
export function volumeToDb(volume: number): number {
  if (!Number.isFinite(volume) || volume <= 0) return SILENCE_DB;
  return METER_FLOOR_DB + 60 * Math.min(volume, 1);
}

// Instant attack, linear release so peaks stay readable at 30 Hz updates.
export function smoothLevel(prev: number, target: number, dtMs: number, releasePerSec = 1.2): number {
  if (target >= prev) return target;
  return Math.max(target, prev - (releasePerSec * dtMs) / 1000);
}

export interface Clock {
  now(): number;
  setTimeout(fn: () => void, ms: number): unknown;
  clearTimeout(handle: unknown): void;
}

const realClock: Clock = {
  now: () => performance.now(),
  setTimeout: (fn, ms) => setTimeout(fn, ms),
  clearTimeout: (h) => clearTimeout(h as ReturnType<typeof setTimeout>),
};

export interface RateLimited<T> {
  push(value: T): void;
  flush(): void;
  cancel(): void;
}

// Sends at most once per interval; the newest value always goes out (trailing edge).
export function rateLimit<T>(intervalMs: number, fn: (v: T) => void, clock: Clock = realClock): RateLimited<T> {
  let last = -Infinity;
  let pending: { v: T } | null = null;
  let timer: unknown = null;

  const fire = (): void => {
    timer = null;
    if (!pending) return;
    const { v } = pending;
    pending = null;
    last = clock.now();
    fn(v);
  };

  return {
    push(value) {
      pending = { v: value };
      if (timer !== null) return;
      const wait = last + intervalMs - clock.now();
      if (wait <= 0) fire();
      else timer = clock.setTimeout(fire, wait);
    },
    flush() {
      if (timer !== null) clock.clearTimeout(timer);
      fire();
    },
    cancel() {
      if (timer !== null) clock.clearTimeout(timer);
      timer = null;
      pending = null;
    },
  };
}

export function peakHold(peak: number, heldMs: number, level: number, dtMs: number, holdMs = 1000, fallPerSec = 0.5): { peak: number; heldMs: number } {
  if (level >= peak) return { peak: level, heldMs: 0 };
  const held = heldMs + dtMs;
  const falling = Math.max(0, held - Math.max(heldMs, holdMs));
  return { peak: Math.max(level, peak - (fallPerSec * falling) / 1000), heldMs: held };
}
