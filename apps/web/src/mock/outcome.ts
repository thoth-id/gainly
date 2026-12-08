export type Outcome = { ok: true } | { ok: false; error: string };
export const ok: Outcome = { ok: true };
export const fail = (error: string): Outcome => ({ ok: false, error });

export function validVolume(v: number): boolean {
  return Number.isFinite(v) && v >= 0 && v <= 1;
}
