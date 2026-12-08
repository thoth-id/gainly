import type { AppOverride, Channel, RunningApp } from "@app/client";

export const APP_DRAG_TYPE = "application/x-app-channel";

export interface AppItem {
  bundleId: string;
  name: string;
  iconVersion: string | null;
  running: boolean;
  /** Explicit routing; null means the app follows the System channel. */
  channelId: string | null;
  active: boolean;
}

export function buildApps(runningApps: readonly RunningApp[], overrides: readonly AppOverride[]): AppItem[] {
  const items = new Map<string, AppItem>();
  for (const a of runningApps) {
    items.set(a.bundleId, { bundleId: a.bundleId, name: a.name, iconVersion: a.iconVersion, running: true, channelId: null, active: false });
  }
  for (const o of overrides) {
    const item = items.get(o.bundleId);
    if (item) {
      item.channelId = o.channelId;
      item.active = o.active;
    } else {
      items.set(o.bundleId, { bundleId: o.bundleId, name: o.appName, iconVersion: null, running: false, channelId: o.channelId, active: o.active });
    }
  }
  return [...items.values()].sort((a, b) => a.name.localeCompare(b.name));
}

interface AppGroups {
  byChannel: Map<string, AppItem[]>;
  orphans: AppItem[];
}

// Apps that follow System are listed in the System channel; the rest in the channel they are routed to.
export function groupApps(apps: readonly AppItem[], channels: readonly Channel[]): AppGroups {
  const byChannel = new Map<string, AppItem[]>(channels.map((c) => [c.id, []]));
  const systemId = channels.find((c) => c.kind === "system")?.id ?? null;
  const orphans: AppItem[] = [];
  for (const app of apps) {
    const home = app.channelId !== null && byChannel.has(app.channelId) ? app.channelId : systemId;
    const list = home === null ? orphans : byChannel.get(home);
    (list ?? orphans).push(app);
  }
  return { byChannel, orphans };
}

// Routing to System means "follow System", so the override is removed instead of set.
export function overrideTarget(channelId: string, channels: readonly Channel[]): string | null {
  return channels.find((c) => c.id === channelId)?.kind === "system" ? null : channelId;
}

export function appHome(app: AppItem, channels: readonly Channel[]): string | null {
  if (app.channelId !== null && channels.some((c) => c.id === app.channelId)) return app.channelId;
  return channels.find((c) => c.kind === "system")?.id ?? null;
}

type ListedApp = AppItem & { ghost: boolean };

export function withGhost(apps: readonly AppItem[], ghost: AppItem | null): ListedApp[] {
  const listed: ListedApp[] = apps.map((a) => ({ ...a, ghost: false }));
  if (ghost === null || apps.some((a) => a.bundleId === ghost.bundleId)) return listed;
  return [...listed, { ...ghost, ghost: true }].sort((a, b) => a.name.localeCompare(b.name));
}

// Only the System channel and app channels take routed apps.
export function acceptsApps(channel: Channel): boolean {
  return channel.kind === "system" || channel.kind === "app";
}

/** Icons that fit on one strip row, counting the "+K" note as one slot. */
const APP_ICONS_MAX = 7;

interface IconRow {
  shown: number;
  hidden: number;
}

export function iconRowSplit(total: number, max: number = APP_ICONS_MAX): IconRow {
  if (total <= max) return { shown: total, hidden: 0 };
  const shown = Math.max(0, max - 1);
  return { shown, hidden: total - shown };
}
