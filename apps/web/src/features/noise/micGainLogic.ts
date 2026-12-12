import type { Command, MicStatus } from "@app/client";

export const MIC_GAIN_MAX_DB = 20;
export const MIC_GAIN_STEP_DB = 0.5;
/** The limiter counts as acting from this much reduction, so a rounding wobble does not light it. */
export const LIMITING_FROM_DB = 0.1;

export function micGainCommand(db: number): Command {
  return { type: "setMicGain", db: clampMicGain(db) };
}

export function micGainSwitchCommand(enabled: boolean): Command {
  return { type: "setMicGain", enabled };
}

export function clampMicGain(db: number): number {
  return Number.isFinite(db) ? Math.min(MIC_GAIN_MAX_DB, Math.max(0, db)) : 0;
}

/** The send controls run 0 to 1; the gain rides on them as a share of its range, in 0.1 dB steps. */
export function gainFromUnit(unit: number): number {
  return Math.round(clampMicGain(unit * MIC_GAIN_MAX_DB) * 10) / 10;
}

export function gainToUnit(db: number): number {
  return clampMicGain(db) / MIC_GAIN_MAX_DB;
}

export function micGainText(db: number): string {
  return `+${clampMicGain(db).toFixed(1)} dB`;
}

export function micGainTitle(db: number): string {
  return db > 0 ? "Boosts the mic in every mix. A limiter at -1 dBFS keeps shouts and laughs from clipping" : "Raise a quiet mic by up to 20 dB in every mix. A limiter at -1 dBFS keeps shouts from clipping";
}

export function micGainSwitchTitle(enabled: boolean): string {
  return enabled ? "Mic gain is on. Click to turn off. The limiter stays on" : "Mic gain is off, the mic plays at 0 dB. Click to turn on. The limiter stays on";
}

export function micGainAnnouncement(enabled: boolean): string {
  return enabled ? "Mic gain on" : "Mic gain off";
}

export function isLimiting(reductionDb: number): boolean {
  return reductionDb >= LIMITING_FROM_DB;
}

/** The gain the engine applies: none while it is switched off, the value kept. */
export function effectiveGainDb(mic: Pick<MicStatus, "gainDb" | "gainEnabled">): number {
  return mic.gainEnabled ? mic.gainDb : 0;
}
