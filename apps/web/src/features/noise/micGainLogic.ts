import type { Command } from "@app/client";

export const MIC_GAIN_MAX_DB = 20;
export const MIC_GAIN_STEP_DB = 0.5;
/** The limiter counts as acting from this much reduction, so a rounding wobble does not light it. */
export const LIMITING_FROM_DB = 0.1;

export function micGainCommand(db: number): Command {
  return { type: "setMicGain", db: clampMicGain(db) };
}

export function clampMicGain(db: number): number {
  return Number.isFinite(db) ? Math.min(MIC_GAIN_MAX_DB, Math.max(0, db)) : 0;
}

export function micGainText(db: number): string {
  return `+${clampMicGain(db).toFixed(1)} dB`;
}

export function micGainTitle(db: number): string {
  return db > 0 ? "Boosts the mic in every mix. A limiter at -1 dBFS keeps shouts and laughs from clipping" : "Raise a quiet mic by up to 20 dB in every mix. A limiter at -1 dBFS keeps shouts from clipping";
}

export function isLimiting(reductionDb: number): boolean {
  return reductionDb >= LIMITING_FROM_DB;
}

/** The second meter reads the mic after the suppressor, gain and limiter; the core sends it when either is on. */
export function micProcessed(noiseActive: boolean, gainDb: number): boolean {
  return noiseActive || gainDb > 0;
}
