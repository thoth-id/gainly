/** Peak level the core reports for silence, in dBFS. */
export const SILENCE_DB = -120;

/** The bottom of a meter: levels at or below it read as empty. */
export const METER_FLOOR_DB = -60;

export function clamp(value: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, value));
}

export function dbToLevel(db: number): number {
  if (!Number.isFinite(db) || db <= METER_FLOOR_DB) return 0;
  return db >= 0 ? 1 : 1 - db / METER_FLOOR_DB;
}

export function volumePercent(volume: number): number {
  return Math.round(clamp(volume, 0, 1) * 100);
}

// The fader is a linear 0..1 scale (the engine maps it to dB), so the spoken value is a percentage.
export function volumeText(volume: number, muted: boolean): string {
  const text = `${volumePercent(volume)}%`;
  return muted ? `${text}, muted` : text;
}
