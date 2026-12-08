import type { Appearance, Channel, Mix, MixId, GlyphId } from "@app/client";

// Display names live here only; renaming a mix is a change to its label and short.
export const MIX_META: Record<MixId, { label: string; short: string; hint: string; icon: GlyphId }> = {
  personal: { label: "Personal", short: "Personal", hint: "What you hear", icon: "headphones" },
  chat: { label: "Chat", short: "Chat", hint: "Sent to chat apps as the virtual mic", icon: "message" },
  stream: { label: "Stream", short: "Stream", hint: "Sent to the virtual stream device", icon: "radio" },
};

// Where a mix goes. The core reports the device names; before it does, the virtual devices
// are named after the product.
export function destinationText(mix: Mix): string {
  if (mix.destination !== "") return mix.destination;
  if (mix.id === "personal") return "No output";
  return mix.id === "chat" ? "Virtual Chat" : "Virtual Stream";
}

export const CHANNEL_ICON: Record<Channel["kind"], GlyphId> = {
  mic: "mic",
  system: "monitor",
  alerts: "bell",
  soundboard: "waveform",
  app: "app",
};

export const NO_APPEARANCE: Appearance = { icon: null, color: null };
