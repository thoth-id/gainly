import { volumePercent, type Channel, type Command, type Effect, type EffectKind, type EffectParams, type IconName } from "@app/client";
import type { Tone } from "../../shared/ui/Badge.tsx";
import { indexAfterDrop } from "../../shared/reorderLogic.ts";

/** Limits of ADR-0042 and its amendment (one effect of each kind per channel); the messages are the core's, so a refused drop reads like a refused command. */
export const MAX_EFFECTS_PER_CHANNEL = 4;
export const MAX_NOISE_SUPPRESSION = 3;
export const MAX_GAIN_DB = 20;
/** The limiter counts as acting from this much reduction, so a rounding wobble does not light it. */
export const LIMITING_FROM_DB = 0.1;

export const TOO_MANY_EFFECTS = `too many effects on the channel (limit ${MAX_EFFECTS_PER_CHANNEL})`;
export const EFFECT_KIND_TAKEN = "the channel already has an effect of this kind";
export const TOO_MANY_NOISE_SUPPRESSION = `too many noise suppression effects (limit ${MAX_NOISE_SUPPRESSION})`;

export const EFFECT_KINDS: readonly EffectKind[] = ["noiseSuppression", "gain"];

interface EffectInfo {
  label: string;
  /** Short name on a chip. */
  chip: string;
  icon: IconName;
  description: string;
  /** What the effect does to the channel that the person should know before using it. */
  note: string | null;
}

export const EFFECT_INFO: Record<EffectKind, EffectInfo> = {
  noiseSuppression: {
    label: "Noise suppression",
    chip: "Noise",
    icon: "graphic_eq",
    description: "Removes keyboard, fans and background noise.",
    note: "For voice. The channel becomes mono. Adds about 50 ms.",
  },
  gain: {
    label: "Gain",
    chip: "Gain",
    icon: "volume_up",
    description: "Lifts a quiet source by up to 20 dB, with a limiter.",
    note: "A limiter at -1 dBFS keeps peaks from clipping, even while the gain is off.",
  },
};

export type EffectSource = { type: "palette"; kind: EffectKind } | { type: "chip"; effect: string };

export interface DropTarget {
  channel: string;
  /** Between chips: 0 is before the first chip, the chain length after the last. */
  slot: number;
}

export type DropPlan =
  | { ok: true; command: Command; announcement: string }
  | { ok: false; reason: string }
  | { ok: "none" };

/** A reason from the core, as a sentence. */
export function reasonText(reason: string): string {
  return reason.charAt(0).toUpperCase() + reason.slice(1);
}

export function isNoise(effect: Pick<Effect, "kind">): boolean {
  return effect.kind === "noiseSuppression";
}

export function noiseSuppressionCount(channels: readonly Pick<Channel, "effects">[]): number {
  return channels.reduce((n, c) => n + c.effects.filter(isNoise).length, 0);
}

export function findEffect(channels: readonly Channel[], id: string): { channel: Channel; index: number; effect: Effect } | null {
  for (const channel of channels) {
    const index = channel.effects.findIndex((e) => e.id === id);
    const effect = channel.effects[index];
    if (effect) return { channel, index, effect };
  }
  return null;
}

/** Why a new effect cannot go on the channel, or null when it can. */
export function addProblem(channels: readonly Channel[], channelId: string, kind: EffectKind): string | null {
  const channel = channels.find((c) => c.id === channelId);
  if (!channel) return `unknown channel: ${channelId}`;
  if (channel.effects.some((e) => e.kind === kind)) return EFFECT_KIND_TAKEN;
  if (channel.effects.length >= MAX_EFFECTS_PER_CHANNEL) return TOO_MANY_EFFECTS;
  if (kind === "noiseSuppression" && noiseSuppressionCount(channels) >= MAX_NOISE_SUPPRESSION) return TOO_MANY_NOISE_SUPPRESSION;
  return null;
}

/** The short word beside a menu item the chain cannot take. */
export function addHint(problem: string): string {
  if (problem === EFFECT_KIND_TAKEN) return "Already added";
  return problem === TOO_MANY_EFFECTS ? "Chain full" : problem === TOO_MANY_NOISE_SUPPRESSION ? `Limit ${MAX_NOISE_SUPPRESSION}` : "Unavailable";
}

/** Why an effect cannot take `index` on a channel, or null. `index` is the final place in the target chain. */
export function moveProblem(channels: readonly Channel[], effectId: string, channelId: string, index: number): string | null {
  const found = findEffect(channels, effectId);
  if (!found) return `unknown effect: ${effectId}`;
  const target = channels.find((c) => c.id === channelId);
  if (!target) return `unknown channel: ${channelId}`;
  const len = target.effects.length;
  if (target.id === found.channel.id) return Number.isInteger(index) && index >= 0 && index < len ? null : "index is out of range";
  if (!Number.isInteger(index) || index < 0 || index > len) return "index is out of range";
  if (target.effects.some((e) => e.kind === found.effect.kind)) return EFFECT_KIND_TAKEN;
  return len >= MAX_EFFECTS_PER_CHANNEL ? TOO_MANY_EFFECTS : null;
}

function placeText(channel: Channel, index: number): string {
  return `${channel.name}, position ${index + 1}`;
}

/** What a drop of `source` on `target` would do: the command, why it is refused, or nothing when the chip stays where it was. */
export function planDrop(channels: readonly Channel[], source: EffectSource, target: DropTarget): DropPlan {
  const channel = channels.find((c) => c.id === target.channel);
  if (!channel) return { ok: false, reason: reasonText(`unknown channel: ${target.channel}`) };
  const slot = Math.max(0, Math.min(target.slot, channel.effects.length));

  if (source.type === "palette") {
    const problem = addProblem(channels, channel.id, source.kind);
    if (problem) return { ok: false, reason: reasonText(problem) };
    return {
      ok: true,
      command: { type: "addEffect", channel: channel.id, kind: source.kind, index: slot },
      announcement: `${EFFECT_INFO[source.kind].label} added to ${placeText(channel, slot)}`,
    };
  }

  const found = findEffect(channels, source.effect);
  if (!found) return { ok: false, reason: reasonText(`unknown effect: ${source.effect}`) };
  const same = found.channel.id === channel.id;
  const index = same ? indexAfterDrop(found.index, slot) : slot;
  if (same && index === found.index) return { ok: "none" };
  const problem = moveProblem(channels, found.effect.id, channel.id, index);
  if (problem) return { ok: false, reason: reasonText(problem) };
  return {
    ok: true,
    command: same ? { type: "moveEffect", effect: found.effect.id, index } : { type: "moveEffect", effect: found.effect.id, channel: channel.id, index },
    announcement: `${EFFECT_INFO[found.effect.kind].label} moved to ${placeText(channel, index)}`,
  };
}

/** Where the chip moves to when the keyboard nudges it one place; null at the ends. */
export function nudgeIndex(index: number, length: number, step: -1 | 1): number | null {
  const to = index + step;
  return to < 0 || to >= length ? null : to;
}

export function moveCommand(effect: string, index: number): Command {
  return { type: "moveEffect", effect, index };
}

export function toggleCommand(effect: Effect): Command {
  return { type: "setEffect", effect: effect.id, enabled: !effect.enabled };
}

export function removeCommand(effect: Effect): Command {
  return { type: "removeEffect", effect: effect.id };
}

export function addCommand(channel: string, kind: EffectKind): Command {
  return { type: "addEffect", channel, kind };
}

export function clampGain(db: number): number {
  return Number.isFinite(db) ? Math.min(MAX_GAIN_DB, Math.max(0, db)) : 0;
}

export function clampStrength(strength: number): number {
  return Number.isFinite(strength) ? Math.min(1, Math.max(0, strength)) : 0;
}

/** The send controls run 0 to 1; the gain rides on them as a share of its range, in 0.1 dB steps. */
export function gainFromUnit(unit: number): number {
  return Math.round(clampGain(unit * MAX_GAIN_DB) * 10) / 10;
}

export function gainToUnit(db: number): number {
  return clampGain(db) / MAX_GAIN_DB;
}

/** The control position, 0 to 1, of an effect's main setting. */
export function paramUnit(params: EffectParams): number {
  return "db" in params ? gainToUnit(params.db) : clampStrength(params.strength);
}

/** The params a control position means for this kind. */
export function paramsFromUnit(kind: EffectKind, unit: number): EffectParams {
  return kind === "gain" ? { db: gainFromUnit(unit) } : { strength: Math.round(clampStrength(unit) * 100) / 100 };
}

export function paramText(params: EffectParams): string {
  return "db" in params ? `+${clampGain(params.db).toFixed(1)} dB` : `${volumePercent(clampStrength(params.strength))}%`;
}

export function paramCommand(effect: Effect, unit: number): Command {
  return { type: "setEffect", effect: effect.id, params: paramsFromUnit(effect.kind, unit) };
}

export function controlLabel(effect: Effect, channelName: string): string {
  return effect.kind === "gain" ? `Gain on ${channelName}` : `Noise suppression strength on ${channelName}`;
}

export function controlTitle(effect: Effect, channelName: string): string {
  if (effect.kind === "gain") return `Boosts ${channelName} in every mix. A limiter at -1 dBFS keeps peaks from clipping`;
  return effect.enabled ? `How much noise is removed from ${channelName}, in every mix` : "Turn noise suppression on to change how much noise is removed";
}

export function levelTitle(effect: Effect, channelName: string): string {
  return `${channelName} level after ${EFFECT_INFO[effect.kind].label.toLowerCase()}`;
}

export function addItemLabel(kind: EffectKind): string {
  return `Add ${EFFECT_INFO[kind].label.toLowerCase()}`;
}

/** Where the drop line goes for a drop at `slot`: before the row it lands on, or after the last row. */
export function dropMark(slot: number | null, index: number, length: number): "before" | "after" | undefined {
  if (slot === null) return undefined;
  if (slot === index) return "before";
  return slot === length && index === length - 1 ? "after" : undefined;
}

export function toggleTitle(effect: Effect): string {
  const { label } = EFFECT_INFO[effect.kind];
  if (effect.enabled) return effect.kind === "gain" ? `${label} is on. Click to turn off. The limiter stays on` : `${label} is on. Click to turn off`;
  return `${label} is off. Click to turn on`;
}

export function toggleAnnouncement(effect: Effect, channelName: string): string {
  return `${EFFECT_INFO[effect.kind].label} on ${channelName} ${effect.enabled ? "off" : "on"}`;
}

export function removeAnnouncement(effect: Effect, channelName: string): string {
  return `${EFFECT_INFO[effect.kind].label} removed from ${channelName}`;
}

export function isLimiting(reductionDb: number): boolean {
  return reductionDb >= LIMITING_FROM_DB;
}

export interface NoiseStatus {
  tone: Tone;
  label: string;
  title: string;
  loading: boolean;
}

/** What the badge next to a noise suppression effect says; none while it is off or reports nothing. */
export function noiseStatus(effect: Effect): NoiseStatus | null {
  const status = effect.status;
  if (effect.kind !== "noiseSuppression" || !effect.enabled || !status) return null;
  switch (status.state) {
    case "failed":
      return { tone: "danger", label: "Failed", title: "The noise model could not load. Turn the effect off and on to try again", loading: false };
    case "active": {
      const missed = status.misses > 0 ? `. ${status.misses} frames played uncleaned because the computer was busy` : "";
      return { tone: "success", label: `+${status.latencyMs} ms`, title: `This channel reaches every mix ${status.latencyMs} ms later${missed}`, loading: false };
    }
    case "off":
    case "loading":
      return { tone: "info", label: "Loading", title: "Loading the noise model. It plays once the channel is open", loading: true };
  }
}

const MUSIC_ICONS: readonly (string | null)[] = ["music", "guitar", "boombox", "podcast"];

/** Noise suppression is made for voice and turns the channel mono: say so for a channel that likely carries music. */
export function voiceWarning(channel: Pick<Channel, "kind" | "appearance">, kind: EffectKind): string | null {
  if (kind !== "noiseSuppression") return null;
  const music = channel.kind === "soundboard" || channel.kind === "system" || MUSIC_ICONS.includes(channel.appearance.icon);
  return music ? "Noise suppression is made for voice and makes this channel mono. It can dull music." : null;
}
