import type { Effect } from "@app/client";

/** The starting chains of the mock: the Mic has both effects, the Voice app cleans a friend's voice, Music is lifted. */
export function sampleChain(channelId: string): Effect[] {
  const active = { state: "active", latencyMs: 50, misses: 0 } as const;
  switch (channelId) {
    case "mic":
      return [
        { id: "mic-noise-suppression", kind: "noiseSuppression", enabled: true, params: { strength: 0.7 }, status: active },
        { id: "mic-gain", kind: "gain", enabled: true, params: { db: 6 } },
      ];
    case "app-3":
      return [{ id: "voice-noise-suppression", kind: "noiseSuppression", enabled: true, params: { strength: 0.5 }, status: active }];
    case "app-2":
      return [{ id: "music-gain", kind: "gain", enabled: true, params: { db: 4 } }];
    default:
      return [];
  }
}
