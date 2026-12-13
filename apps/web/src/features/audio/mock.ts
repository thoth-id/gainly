import { MIX_IDS, SILENCE_DB, type Appearance, type CaptureReason, type MixId, type Send, type State } from "@app/client";
import { sampleChain } from "../effects/sample.ts";
import { clamp01, volumeToDb } from "../../shared/levels.ts";
import { fail, ok, validVolume } from "../../mock/outcome.ts";
import type { MockFeature } from "../../mock/types.ts";

const NO_APPEARANCE: Appearance = { icon: null, color: null };

// Stands in for the core: a source is read while its personal send can be heard (and, for the mic,
// the switch is on; for an app, one of its overrides is playing).
function refreshCapture(s: State): void {
  const personalMix = s.mixes.find((m) => m.id === "personal")!;
  for (const channel of s.channels) {
    const send = channel.sends.personal;
    const heard = !send.muted && send.volume > 0 && !personalMix.muted && personalMix.volume > 0 && s.selection.personalOutputUid !== null;
    const sounding =
      channel.kind === "mic" ? s.mic.enabled : channel.kind === "app" ? s.overrides.some((o) => o.channelId === channel.id && o.active) : channel.kind === "system" || channel.kind === "alerts";
    const reasons: CaptureReason[] = sounding && heard ? ["personal"] : [];
    channel.capture = { active: reasons.length > 0, reasons };
  }
  const mic = s.channels.find((c) => c.kind === "mic");
  s.mic.reasons = mic?.capture.reasons ?? [];
  s.mic.active = mic?.capture.active ?? false;
}

export function wobble(t: number, phase: number, depth: number): number {
  const v = 0.5 + 0.5 * Math.sin(t * 2.3 + phase) * Math.sin(t * 0.7 + phase * 2);
  return -depth * (1 - v) - 3;
}

export const audioMock: MockFeature = {
  initial: () => {
    const send = (muted = false): Send => ({ volume: 1, muted, pushToTalk: false });
    return {
      engine: { running: true, driverInstalled: true, sampleRate: 48000, xruns: 0, message: null },
      channels: [
        { id: "mic", name: "Mic", kind: "mic", muted: false, sends: { personal: send(), chat: send(), stream: send() }, appearance: { ...NO_APPEARANCE }, capture: { active: false, reasons: [] }, effects: sampleChain("mic") },
        { id: "system", name: "System", kind: "system", muted: false, sends: { personal: send(), chat: send(true), stream: send() }, appearance: { ...NO_APPEARANCE }, capture: { active: false, reasons: [] }, effects: sampleChain("system") },
        { id: "alerts", name: "Alerts", kind: "alerts", muted: false, sends: { personal: send(), chat: send(true), stream: send(true) }, appearance: { ...NO_APPEARANCE }, capture: { active: false, reasons: [] }, effects: sampleChain("alerts") },
        { id: "soundboard", name: "Soundboard", kind: "soundboard", muted: false, sends: { personal: send(), chat: send(), stream: send() }, appearance: { ...NO_APPEARANCE }, capture: { active: false, reasons: [] }, effects: sampleChain("soundboard") },
        { id: "app-1", name: "Browser", kind: "app", muted: false, sends: { personal: send(), chat: send(true), stream: send() }, appearance: { icon: "globe", color: "blue" }, capture: { active: false, reasons: [] }, effects: sampleChain("app-1") },
        { id: "app-2", name: "Music", kind: "app", muted: false, sends: { personal: send(), chat: send(true), stream: { volume: 0, muted: false, pushToTalk: false } }, appearance: { icon: "music", color: "purple" }, capture: { active: false, reasons: [] }, effects: sampleChain("app-2") },
        { id: "app-3", name: "Voice", kind: "app", muted: false, sends: { personal: send(), chat: send(), stream: send(true) }, appearance: { icon: "phone", color: "green" }, capture: { active: false, reasons: [] }, effects: sampleChain("app-3") },
      ],
      mixes: [
        { id: "personal", name: "Personal", volume: 1, muted: false, destination: "Headphones", appearance: { ...NO_APPEARANCE }, hidden: false },
        { id: "chat", name: "Chat", volume: 1, muted: false, destination: "Virtual Chat", appearance: { ...NO_APPEARANCE }, hidden: false },
        { id: "stream", name: "Stream", volume: 1, muted: false, destination: "Virtual Stream", appearance: { icon: "radio", color: "red" }, hidden: false },
      ],
      overrides: [
        { bundleId: "com.apple.Safari", appName: "Safari", channelId: "app-1", active: true },
        { bundleId: "com.google.Chrome", appName: "Chrome", channelId: "app-1", active: false },
        { bundleId: "com.spotify.client", appName: "Spotify", channelId: "app-2", active: true },
        { bundleId: "com.hnc.Discord", appName: "Discord", channelId: "app-3", active: true },
        { bundleId: "us.zoom.xos", appName: "Zoom", channelId: "app-3", active: false },
      ],
      runningApps: [
        { bundleId: "com.spotify.client", name: "Spotify", pid: 4101, iconVersion: null },
        { bundleId: "com.hnc.Discord", name: "Discord", pid: 4230, iconVersion: null },
        { bundleId: "com.apple.Safari", name: "Safari", pid: 512, iconVersion: null },
        { bundleId: "com.tinyspeck.slackmacgap", name: "Slack", pid: 777, iconVersion: null },
        { bundleId: "com.apple.Notes", name: "Notes", pid: 801, iconVersion: null },
      ],
      dialMix: "personal",
      listen: "personal",
      hardwareVolume: "headphones",
      hardwareTarget: null,
    };
  },
  settle: refreshCapture,
  apply(s, c) {
    const channel = "channel" in c ? s.channels.find((ch) => ch.id === c.channel) : undefined;
    if ("channel" in c && c.type !== "setOverride" && !channel) return fail(`unknown channel: ${c.channel}`);
    const mixOf = (id: MixId) => s.mixes.find((m) => m.id === id);
    if ("mix" in c && !MIX_IDS.includes(c.mix)) return fail(`unknown mix: ${c.mix}`);
    switch (c.type) {
    case "setVolume":
      if (!validVolume(c.volume)) return fail("volume out of range");
      channel!.sends[c.mix].volume = c.volume;
      return ok;
    case "adjustVolume":
      channel!.sends[c.mix].volume = clamp01(channel!.sends[c.mix].volume + c.delta);
      return ok;
    case "setMute":
      channel!.sends[c.mix].muted = c.muted;
      return ok;
    case "setChannelMute":
      channel!.muted = c.muted;
      return ok;
    case "setMixVolume":
      if (!validVolume(c.volume)) return fail("volume out of range");
      mixOf(c.mix)!.volume = c.volume;
      return ok;
    case "setMixMute":
      mixOf(c.mix)!.muted = c.muted;
      return ok;
    case "setMixHidden":
      if (c.hidden && !s.mixes.some((m) => m.id !== c.mix && !m.hidden)) return fail("at least one mix must stay visible");
      mixOf(c.mix)!.hidden = c.hidden;
      return ok;
    case "addChannel": {
      const name = c.name.trim();
      if (!name) return fail("name is empty");
      const sends = { volume: 1, muted: false, pushToTalk: false };
      s.channels.push({
        id: `app-${Date.now().toString(36)}`,
        name,
        kind: "app",
        sends: { personal: { ...sends }, chat: { ...sends, muted: true }, stream: { ...sends } },
        muted: false,
        appearance: { ...NO_APPEARANCE },
        capture: { active: false, reasons: [] },
        effects: [],
      });
      return ok;
    }
    case "renameChannel": {
      const name = c.name.trim();
      if (!name) return fail("name is empty");
      channel!.name = name;
      return ok;
    }
    case "removeChannel":
      if (channel!.kind !== "app") return fail("only app channels can be removed");
      s.channels = s.channels.filter((ch) => ch.id !== c.channel);
      s.overrides = s.overrides.filter((o) => o.channelId !== c.channel);
      // A talk on this channel alone ends with it; an allPushToTalk talk goes on without it.
      if (typeof s.talk.active?.target === "object" && s.talk.active.target.channel === c.channel) s.talk.active = null;
      return ok;
    case "moveChannel": {
      if (!Number.isInteger(c.index) || c.index < 0 || c.index >= s.channels.length) return fail("index out of range");
      s.channels = s.channels.filter((ch) => ch.id !== c.channel);
      s.channels.splice(c.index, 0, channel!);
      return ok;
    }
    case "setOverride": {
      s.overrides = s.overrides.filter((o) => o.bundleId !== c.bundleId);
      if (c.channel !== null) {
        const target = s.channels.find((ch) => ch.id === c.channel);
        if (!target) return fail(`unknown channel: ${c.channel}`);
        if (target.kind !== "app") return fail("override target must be an app channel");
        s.overrides.push({
          bundleId: c.bundleId,
          appName: c.appName,
          channelId: c.channel,
          active: s.runningApps.some((a) => a.bundleId === c.bundleId),
        });
      }
      return ok;
    }
    case "setChannelAppearance":
      channel!.appearance = { ...c.appearance };
      return ok;
    case "setMixAppearance":
      mixOf(c.mix)!.appearance = { ...c.appearance };
      return ok;
    case "setDialMix":
      if (!MIX_IDS.includes(c.mix)) return fail(`unknown mix: ${c.mix}`);
      s.dialMix = c.mix;
      return ok;
    case "setListen":
      if (c.listen !== "none" && !MIX_IDS.includes(c.listen)) return fail(`unknown listen: ${c.listen}`);
      s.listen = c.listen;
      if (c.listen !== "none") s.dialMix = c.listen;
      return ok;
    case "setHardwareVolume":
      if (c.hardwareVolume !== "headphones" && c.hardwareVolume !== "playingApp") return fail(`unknown hardware volume: ${c.hardwareVolume}`);
      s.hardwareVolume = c.hardwareVolume;
      s.hardwareTarget = null;
      return ok;
      default:
        return null;
    }
  },
  meters(state, t) {
    const channels: Record<string, [number, number]> = {};
    const sends: Record<string, Record<MixId, [number, number]>> = {};
    state.channels.forEach((c, i) => {
      const quiet = c.kind === "soundboard" && state.playing.length === 0;
      const input: [number, number] = quiet ? [SILENCE_DB, SILENCE_DB] : [wobble(t, i, 40), wobble(t, i + 0.4, 40)];
      channels[c.id] = input;
      const after = (mix: MixId): [number, number] => {
        const send = c.sends[mix];
        const drop = send.muted ? SILENCE_DB : volumeToDb(send.volume);
        return [Math.max(SILENCE_DB, input[0] + drop), Math.max(SILENCE_DB, input[1] + drop)];
      };
      sends[c.id] = { personal: after("personal"), chat: after("chat"), stream: after("stream") };
    });
    return {
      channels,
      sends,
      mixes: {
        personal: [wobble(t, 5, 30), wobble(t, 5.3, 30)],
        chat: [wobble(t, 7, 45), wobble(t, 7.3, 45)],
        stream: [wobble(t, 9, 30), wobble(t, 9.3, 30)],
      },
    };
  },
};
