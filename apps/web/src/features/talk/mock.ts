import { MIX_IDS, type State } from "@app/client";
import { fail, ok } from "../../mock/outcome.ts";
import type { MockFeature } from "../../mock/types.ts";

// The scene Privacy replaced, so turning it off puts it back.
const sceneBeforePrivacy = new WeakMap<State, string>();

export const talkMock: MockFeature = {
  initial: () => ({
    mic: { enabled: true, active: true, reasons: ["personal"] },
    talk: { active: null, mutedSpeech: false },
    privacy: { enabled: false, sceneId: "scene-brb" },
    mediaPause: { paused: [], skipped: [] },
  }),
  apply(s, c) {
    switch (c.type) {
    case "setMicEnabled":
      s.mic.enabled = c.enabled;
      return ok;
    case "talk": {
      const unknown = [...c.open, ...c.close].find((m) => !MIX_IDS.includes(m));
      if (unknown) return fail(`unknown mix: ${unknown}`);
      const target = c.target ?? { channel: s.channels.find((ch) => ch.kind === "mic")?.id ?? "mic" };
      if (target !== "allPushToTalk" && !s.channels.some((ch) => ch.id === target.channel)) return fail(`unknown channel: ${target.channel}`);
      s.talk.active = { open: c.open, close: c.close, target, latched: c.latched ?? false };
      return ok;
    }
    case "stopTalk":
      s.talk.active = null;
      return ok;
    case "setPushToTalk":
      if (!MIX_IDS.includes(c.mix)) return fail(`unknown mix: ${c.mix}`);
      {
        const channel = s.channels.find((ch) => ch.id === (c.channel ?? "mic"));
        if (!channel) return fail(`unknown channel: ${c.channel}`);
        channel.sends[c.mix].pushToTalk = c.enabled;
      }
      return ok;
    case "setPrivacy":
      if (c.enabled === s.privacy.enabled) return ok;
      if (c.enabled) {
        s.talk.active = null;
        if (s.privacy.sceneId !== null && s.video.scenes.some((scene) => scene.id === s.privacy.sceneId)) {
          sceneBeforePrivacy.set(s, s.video.activeSceneId);
          s.video.activeSceneId = s.privacy.sceneId;
        }
      } else {
        const before = sceneBeforePrivacy.get(s);
        if (before !== undefined && s.video.scenes.some((scene) => scene.id === before)) s.video.activeSceneId = before;
        sceneBeforePrivacy.delete(s);
      }
      s.privacy.enabled = c.enabled;
      return ok;
    case "setPrivacyScene":
      if (c.sceneId !== null && !s.video.scenes.some((scene) => scene.id === c.sceneId)) return fail(`unknown scene: ${c.sceneId}`);
      s.privacy.sceneId = c.sceneId;
      return ok;
    case "pauseMedia":
      s.mediaPause = {
        paused: [
          { bundleId: "com.spotify.client", name: "Spotify", how: "paused" },
          { bundleId: "com.apple.Safari", name: "Safari", how: "paused" },
        ],
        skipped: [{ bundleId: "com.google.Chrome", name: "Google Chrome", reason: "javascriptOff" }],
      };
      return ok;
    case "resumeMedia":
      s.mediaPause = { paused: [], skipped: [] };
      return ok;
      default:
        return null;
    }
  },
};
