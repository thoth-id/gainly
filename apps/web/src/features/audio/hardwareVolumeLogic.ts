import type { HardwareVolume, State } from "@app/client";

export const HARDWARE_VOLUME_OPTIONS: readonly HardwareVolume[] = ["headphones", "playingApp"];

const LABEL: Record<HardwareVolume, string> = { headphones: "Headphones", playingApp: "Playing app" };

export function hardwareVolumeLabel(mode: HardwareVolume): string {
  return LABEL[mode];
}

export function hardwareVolumeTitle(mode: HardwareVolume): string {
  return mode === "headphones"
    ? "The Mac volume keys and the Virtual Output slider set the Personal level, your headphones"
    : "The Mac volume keys and the Virtual Output slider set the Personal send of the app that is playing. The Personal level while none plays";
}

export function hardwareVolumeAnnouncement(mode: HardwareVolume): string {
  return mode === "headphones" ? "Volume keys set the headphones" : "Volume keys set the playing app";
}

export function hardwareVolumeCaption(state: Pick<State, "hardwareVolume" | "hardwareTarget" | "channels">): string {
  const target = state.hardwareVolume === "playingApp" ? state.channels.find((c) => c.id === state.hardwareTarget) : undefined;
  return target ? `Keys act on ${target.name} now.` : "Keys act on your headphones now.";
}
