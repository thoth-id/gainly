/** `1 sound`, `2 sounds`; pass `many` when the plural is irregular. */
export function plural(n: number, one: string, many: string = `${one}s`): string {
  return `${n} ${n === 1 ? one : many}`;
}

/** `3:07`, or `1:02:03` from an hour up. */
export function formatClock(seconds: number): string {
  const total = Number.isFinite(seconds) ? Math.max(0, Math.floor(seconds)) : 0;
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = String(total % 60).padStart(2, "0");
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${s}` : `${m}:${s}`;
}

/** A clip length: `2.9 s`, `12 s`, `1:05`. */
export function formatDuration(ms: number): string {
  const seconds = ms / 1000;
  if (seconds < 10) return `${seconds.toFixed(1)} s`;
  const whole = Math.round(seconds);
  return whole < 60 ? `${whole} s` : `${Math.floor(whole / 60)}:${String(whole % 60).padStart(2, "0")}`;
}

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${Math.round(bytes / 1024)} KB`;
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}

/** 48000 as "48 kHz", 44100 as "44.1 kHz". */
export function formatKilohertz(hz: number): string {
  return `${Number((hz / 1000).toFixed(1))} kHz`;
}

/** 10.666 as "10.7 ms", 20 as "20 ms". */
export function formatMs(ms: number): string {
  return `${Number(ms.toFixed(1))} ms`;
}

/** -18.44 as "-18.4 dB". */
export function formatDb(db: number): string {
  return `${db.toFixed(1)} dB`;
}
