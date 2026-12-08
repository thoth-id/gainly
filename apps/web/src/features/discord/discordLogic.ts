import type { Discord, DiscordDevice, DiscordStatus, OwnDevice } from "@app/client";
import type { Tone } from "../../shared/ui/Badge.tsx";

export const DISCORD_DEVELOPERS_URL = "https://discord.com/developers/applications";

export const STATUS_LABEL: Record<DiscordStatus, string> = {
  off: "Off",
  connecting: "Connecting",
  needsAuthorization: "Needs authorization",
  connected: "Connected",
  error: "Error",
};

export const STATUS_TONE: Record<DiscordStatus, Tone> = {
  off: "neutral",
  connecting: "info",
  needsAuthorization: "warning",
  connected: "success",
  error: "danger",
};

export function statusNote(discord: Discord): string | null {
  if (discord.message !== null && discord.message !== "") return discord.message;
  switch (discord.status) {
    case "connecting":
      return "Waiting for the Discord app. Open Discord and it connects on its own.";
    case "needsAuthorization":
      return "Discord has to allow this app once.";
    case "off":
      return discord.configured ? null : "Add your Discord application below to connect.";
    default:
      return null;
  }
}

/** Both fields are needed: the core cannot read the stored secret back, so a change sends both. */
export function canSaveApp(clientId: string, clientSecret: string): boolean {
  return clientId.trim() !== "" && clientSecret.trim() !== "";
}

export function canConnect(discord: Discord): boolean {
  return discord.configured && discord.status !== "connected";
}

export function connectLabel(status: DiscordStatus): string {
  return status === "needsAuthorization" ? "Authorize in Discord" : "Connect to Discord";
}

/** Virtual Chat is the app's own mic device, the one whose uid ends like this (ADR-0008). */
const VIRTUAL_CHAT_UID_SUFFIX = ".device.mic";

export function virtualChat(own: readonly OwnDevice[]): OwnDevice | null {
  return own.find((d) => d.direction === "input" && d.uid.endsWith(VIRTUAL_CHAT_UID_SUFFIX)) ?? null;
}

function deviceNamed(devices: readonly DiscordDevice[], name: string): DiscordDevice | null {
  const wanted = name.trim().toLowerCase();
  return devices.find((d) => d.name.toLowerCase() === wanted) ?? null;
}

/** Discord lists the own device under its own id, so it is found by name. */
export function usesVirtualChat(discord: Discord, own: readonly OwnDevice[]): boolean {
  const chat = virtualChat(own);
  if (chat === null || discord.inputId === null) return false;
  return deviceNamed(discord.inputDevices, chat.name)?.id === discord.inputId;
}
