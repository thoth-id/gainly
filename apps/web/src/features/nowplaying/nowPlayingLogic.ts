import { PRODUCT_NAME } from "../../generated/brand.ts";
import { mediaHints } from "../talk/mediaLogic.ts";
import { formatClock } from "../../shared/format.ts";
import type { Channel, Command, MixId, Player, State } from "@app/client";

const NOW_PLAYING_MIX: MixId = "personal";

export function watchCommand(enabled: boolean): Command {
  return { type: "watchNowPlaying", enabled };
}

export function isPlaying(player: Player): boolean {
  return player.state === "playing";
}

/**
 * Seconds into the track at `nowMs`, moved on from the core's reading and kept inside the track.
 * `receivedAtMs` is when this browser got the reading, on its own clock: the core's `updatedAt` is
 * the Mac's clock and is only used to tell one reading from the next.
 */
export function currentPosition(player: Player, receivedAtMs: number, nowMs: number): number {
  const elapsed = isPlaying(player) && receivedAtMs > 0 ? Math.max(0, nowMs - receivedAtMs) / 1000 : 0;
  const position = Math.max(0, player.position + elapsed * player.rate);
  return player.duration === null ? position : Math.min(position, player.duration);
}

export function progressOf(position: number, duration: number | null): number | null {
  if (duration === null || duration <= 0) return null;
  return Math.min(1, Math.max(0, position / duration));
}

export function progressText(position: number, duration: number | null): string {
  return duration === null ? formatClock(position) : `${formatClock(position)} of ${formatClock(duration)}`;
}

export function playPauseCommand(player: Player): Command {
  return { type: "mediaControl", player: player.id, action: isPlaying(player) ? "pause" : "play" };
}

export function skipCommand(player: Player, action: "next" | "previous"): Command {
  return { type: "mediaControl", player: player.id, action };
}

export function seekCommand(player: Player, position: number): Command {
  return { type: "mediaControl", player: player.id, action: "seek", position: Math.max(0, Math.round(position * 1000) / 1000) };
}

export const SKIP_SECONDS = 10;
export const RATES: readonly number[] = [1, 1.25, 1.5, 2];

export function volumeCommand(player: Player, volume: number): Command {
  return { type: "mediaControl", player: player.id, action: "setVolume", volume: Math.min(1, Math.max(0, Math.round(volume * 100) / 100)) };
}

export function mutedCommand(player: Player, muted: boolean): Command {
  return { type: "mediaControl", player: player.id, action: "setMuted", muted };
}

/** `seconds` is negative to go back. */
export function skipByCommand(player: Player, seconds: number): Command {
  return { type: "mediaControl", player: player.id, action: "skip", seconds };
}

export function rateCommand(player: Player, rate: number): Command {
  return { type: "mediaControl", player: player.id, action: "setRate", rate };
}

export function rateLabel(rate: number): string {
  return `${Number(rate.toFixed(2))}x`;
}

export function canPlayPause(player: Player): boolean {
  return isPlaying(player) ? player.capabilities.pause : player.capabilities.play;
}

interface PlayerLines {
  primary: string | null;
  secondary: string | null;
  meta: string | null;
}

export function playerLines(player: Player): PlayerLines {
  const byline = [player.artist, player.album].filter((part): part is string => part !== null && part !== "").join(" · ");
  return { primary: player.title, secondary: byline === "" ? null : byline, meta: player.host };
}

export function playerLabel(player: Player): string {
  return [player.title ?? player.appName, player.artist].filter((part) => part !== null && part !== "").join(", ");
}

export interface PlayerGroup {
  bundleId: string;
  appName: string;
  channel: string | null;
  players: Player[];
}

export function groupByApp(players: readonly Player[]): PlayerGroup[] {
  const groups: PlayerGroup[] = [];
  for (const player of players) {
    const group = groups.find((g) => g.bundleId === player.bundleId);
    if (group) group.players.push(player);
    else groups.push({ bundleId: player.bundleId, appName: player.appName, channel: player.channel, players: [player] });
  }
  return groups;
}

/** An app that only makes sound: the core has no track data for it and nothing to ask it. */
function isSoundOnly(player: Player): boolean {
  return player.hint === null && player.source === "app";
}

interface PlayerSections {
  groups: PlayerGroup[];
  soundOnly: Player[];
  /** Apps the core could not ask: each needs a change in macOS or in the app. */
  hints: Player[];
}

export function sectionPlayers(players: readonly Player[]): PlayerSections {
  return {
    groups: groupByApp(players.filter((p) => p.hint === null && p.source !== "app")),
    soundOnly: players.filter(isSoundOnly),
    hints: players.filter((p) => p.hint !== null),
  };
}

export function hintText(player: Player): string | null {
  if (player.hint === null) return null;
  if (player.hint === "notAsked") return `${player.appName} is playing, but ${PRODUCT_NAME} has not been allowed to control it yet. Choose Allow access, then OK in the macOS prompt.`;
  return mediaHints([{ bundleId: player.bundleId, name: player.appName, reason: player.hint }])[0] ?? null;
}

/** The entry stands for an app macOS was never asked about: the page offers the prompt. */
export function needsAccess(player: Player): boolean {
  return player.hint === "notAsked";
}

export function allowCommand(player: Player): Command {
  return { type: "allowMediaAccess", bundleId: player.bundleId };
}

interface ChannelSend {
  channel: Channel;
  volume: number;
  muted: boolean;
}

export function channelSend(state: State, player: Pick<Player, "channel">): ChannelSend | null {
  if (player.channel === null) return null;
  const channel = state.channels.find((c) => c.id === player.channel);
  if (!channel) return null;
  const send = channel.sends[NOW_PLAYING_MIX];
  return { channel, volume: send.volume, muted: send.muted };
}

export function setSendVolumeCommand(channel: string, volume: number): Command {
  return { type: "setVolume", channel, mix: NOW_PLAYING_MIX, volume };
}

export function setSendMuteCommand(channel: string, muted: boolean): Command {
  return { type: "setMute", channel, mix: NOW_PLAYING_MIX, muted };
}

/** The artwork address the card loads. The core's own path is used as it is; anything but https is dropped. */
export function artworkSrc(url: string | null): string | null {
  if (url === null) return null;
  if (url.startsWith("/artwork/")) return url;
  return url.startsWith("https://") ? url : null;
}
