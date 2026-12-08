import type { Discord, DiscordDevice, State } from "@app/client";
import { fail, ok } from "../../mock/outcome.ts";
import type { MockFeature } from "../../mock/types.ts";

const INPUTS: DiscordDevice[] = [{ id: "default", name: "Default" }, { id: "mic", name: "Virtual Chat" }, { id: "wave", name: "Wave:3" }];
const OUTPUTS: DiscordDevice[] = [{ id: "default", name: "Default" }, { id: "headphones", name: "Headphones" }];

const OFF: Discord = { status: "off", message: null, configured: false, inputId: null, outputId: null, inputDevices: [], outputDevices: [], mute: false, deaf: false };

function find(devices: DiscordDevice[], value: string, own: State["devices"]["own"]): string | null {
  const wanted = (own.find((d) => d.uid === value)?.name ?? value).trim().toLowerCase();
  return devices.find((d) => d.id === value || d.name.toLowerCase() === wanted)?.id ?? null;
}

/** A Client ID of "offline" or "error" starts in that state, so every status can be tried with ?mock. */
function afterSave(clientId: string): Discord {
  switch (clientId.trim()) {
    case "offline":
      return { ...OFF, status: "connecting", configured: true, message: "Discord is not running" };
    case "error":
      return { ...OFF, status: "error", configured: true, message: "Discord refused the token: invalid_client" };
    default:
      return { ...OFF, status: "needsAuthorization", configured: true };
  }
}

export const discordMock: MockFeature = {
  initial: () => ({ discord: { ...OFF } }),
  apply(s, c) {
    switch (c.type) {
      case "setDiscordApp":
        s.discord = c.clientId.trim() ? afterSave(c.clientId) : { ...OFF };
        return ok;
      case "connectDiscord":
        if (!s.discord.configured) return fail("set the Discord application first");
        s.discord = { ...s.discord, status: "connected", message: null, inputId: "default", outputId: "default", inputDevices: INPUTS, outputDevices: OUTPUTS };
        return ok;
      case "setDiscordDevices": {
        if (s.discord.status !== "connected") return fail("Discord is not connected");
        const input = c.input ? find(INPUTS, c.input, s.devices.own) : s.discord.inputId;
        const output = c.output ? find(OUTPUTS, c.output, s.devices.own) : s.discord.outputId;
        if (!input || !output) return fail("Discord has no such device");
        s.discord = { ...s.discord, inputId: input, outputId: output };
        return ok;
      }
      case "setDiscordMute":
        if (s.discord.status !== "connected") return fail("Discord is not connected");
        s.discord.mute = c.muted;
        return ok;
      case "setDiscordDeaf":
        if (s.discord.status !== "connected") return fail("Discord is not connected");
        s.discord.deaf = c.deafened;
        return ok;
      default:
        return null;
    }
  },
};
