import { volumePercent, type Command, type NoiseSuppression } from "@app/client";
import type { Tone } from "../../shared/ui/Badge.tsx";

export interface NoiseStatus {
  tone: Tone;
  label: string;
  title: string;
  loading: boolean;
}

export function noiseToggleCommand(noise: NoiseSuppression): Command {
  return { type: "setNoiseSuppression", enabled: !noise.enabled };
}

export function noiseStrengthCommand(strength: number): Command {
  return { type: "setNoiseSuppression", strength };
}

export function noiseToggleTitle(noise: NoiseSuppression): string {
  return noise.enabled ? "Noise suppression is on. Click to turn off" : "Clean keyboard, fans and background voices from the mic. Adds about 40 ms";
}

export function noiseAnnouncement(enabled: boolean): string {
  return enabled ? "Noise suppression on" : "Noise suppression off";
}

export function noiseStrengthTitle(enabled: boolean): string {
  return enabled ? "How much noise is removed from the mic, in every mix" : "Turn noise suppression on to change how much noise is removed";
}

export function noiseStrengthText(strength: number): string {
  return `${volumePercent(strength)}%`;
}

/** What the badge next to the toggle says; none while it is off. */
export function noiseStatus(noise: NoiseSuppression): NoiseStatus | null {
  if (!noise.enabled) return null;
  switch (noise.state) {
    case "failed":
      return { tone: "danger", label: "Failed", title: "The noise model could not load. Turn it off and on to try again", loading: false };
    case "active": {
      const missed = noise.misses > 0 ? `. ${noise.misses} frames played uncleaned because the computer was busy` : "";
      return { tone: "success", label: `+${noise.latencyMs} ms`, title: `The mic reaches every mix ${noise.latencyMs} ms later${missed}`, loading: false };
    }
    case "off":
    case "loading":
      return { tone: "info", label: "Loading", title: "Loading the noise model. It plays once the mic is open", loading: true };
  }
}
