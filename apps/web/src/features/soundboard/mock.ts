import type { Command, Sound, State } from "@app/client";
import { fail, ok, validVolume, type Outcome } from "../../mock/outcome.ts";
import type { MockFeature } from "../../mock/types.ts";

function initialSounds(): Sound[] {
  const sound = (id: string, name: string, emoji: string | null, category: string | null, durationMs: number, mode: Sound["mode"] = "play"): Sound => ({
    id,
    name,
    emoji,
    category,
    volume: 1,
    mode,
    durationMs,
    file: `${id}.wav`,
  });
  return [
    sound("snd-horn", "Air horn", "📯", "Alerts", 2400),
    sound("snd-bell", "Bell", "🔔", "Alerts", 1800, "restart"),
    sound("snd-siren", "Siren", "🚨", "Alerts", 6000, "toggle"),
    sound("snd-clap", "Applause", "👏", "Reactions", 3200),
    sound("snd-laugh", "Laugh track", "🤣", "Reactions", 4100),
    sound("snd-wow", "Wow", "😱", "Reactions", 1200),
    sound("snd-drum", "Rimshot", "🥁", "Reactions", 1500, "restart"),
    sound("snd-duck", "Quack", "🦆", null, 900),
    sound("snd-intro", "Intro jingle", null, null, 8200, "toggle"),
  ];
}


class FakePlayback {
  private started = new Map<string, number>();

  playing(): string[] {
    return [...this.started.keys()];
  }

  progress(sounds: readonly Sound[], now: number): Record<string, number> {
    return Object.fromEntries(
      sounds.flatMap((s) => {
        const start = this.started.get(s.id);
        return start === undefined ? [] : [[s.id, Math.min(1, (now - start) / s.durationMs)] as const];
      }),
    );
  }

  press(sound: Sound, now: number): void {
    if (sound.mode === "toggle" && this.started.has(sound.id)) this.started.delete(sound.id);
    else this.started.set(sound.id, now);
  }

  stop(id: string): void {
    this.started.delete(id);
  }

  stopAll(): void {
    this.started.clear();
  }

  tick(sounds: readonly Sound[], now: number): boolean {
    const before = this.started.size;
    for (const [id, start] of this.started) {
      const sound = sounds.find((s) => s.id === id);
      if (!sound || now - start >= sound.durationMs) this.started.delete(id);
    }
    return this.started.size !== before;
  }
}

const playbacks = new WeakMap<State, FakePlayback>();

function playbackOf(s: State): FakePlayback {
  let playback = playbacks.get(s);
  if (!playback) {
    playback = new FakePlayback();
    playbacks.set(s, playback);
  }
  return playback;
}

const MAX_NAME = 64;
const MAX_CATEGORY = 32;

function applySoundCommand(s: State, c: Extract<Command, { type: "playSound" | "stopSound" | "stopAllSounds" | "updateSound" | "removeSound" | "moveSound" }>, playback: FakePlayback, now: number): Outcome {
  if (c.type === "stopAllSounds") {
    playback.stopAll();
    s.playing = [];
    return ok;
  }
  const index = s.sounds.findIndex((x) => x.id === c.sound);
  const sound = s.sounds[index];
  if (!sound) return fail(`unknown sound: ${c.sound}`);
  switch (c.type) {
    case "playSound":
      playback.press(sound, now);
      s.playing = playback.playing();
      return ok;
    case "stopSound":
      playback.stop(sound.id);
      s.playing = playback.playing();
      return ok;
    case "updateSound": {
      if (c.name !== undefined && (c.name.trim() === "" || c.name.trim().length > MAX_NAME)) return fail("invalid name");
      if (c.category !== undefined && c.category.trim().length > MAX_CATEGORY) return fail("invalid name");
      if (c.volume !== undefined && !validVolume(c.volume)) return fail("volume out of range");
      if (c.name !== undefined) sound.name = c.name.trim();
      if (c.emoji !== undefined) sound.emoji = c.emoji.trim() === "" ? null : c.emoji.trim();
      if (c.category !== undefined) sound.category = c.category.trim() === "" ? null : c.category.trim();
      if (c.volume !== undefined) sound.volume = c.volume;
      if (c.mode !== undefined) sound.mode = c.mode;
      return ok;
    }
    case "removeSound":
      playback.stop(sound.id);
      s.sounds.splice(index, 1);
      s.playing = playback.playing();
      return ok;
    case "moveSound": {
      if (!Number.isInteger(c.index) || c.index < 0 || c.index >= s.sounds.length) return fail("index out of range");
      s.sounds.splice(index, 1);
      s.sounds.splice(c.index, 0, sound);
      return ok;
    }
  }
}

const MAX_SOUND_BYTES = 20 * 1024 * 1024;
const SOUND_TYPES = new Set(["audio/wav", "audio/x-wav", "audio/aiff", "audio/mpeg", "audio/mp4", "audio/x-m4a", "audio/aac", "audio/x-caf"]);

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), { status, headers: { "Content-Type": "application/json" } });
}

let nextSound = 1;

export const soundboardMock: MockFeature = {
  initial: () => ({ sounds: initialSounds(), playing: [] }),
  apply(s, c, now) {
    if ("sound" in c || c.type === "stopAllSounds") return applySoundCommand(s, c, playbackOf(s), now);
    return null;
  },
  tick(s, now) {
    const changed = playbackOf(s).tick(s.sounds, now);
    if (changed) s.playing = playbackOf(s).playing();
    return changed;
  },
  meters: (s, _t, now) => ({ sounds: playbackOf(s).progress(s.sounds, now) }),
  async http({ url, method, body }, s, changed) {
    if (url.pathname !== "/api/v1/sounds" || method !== "POST") return null;
    if (!(body instanceof Blob)) return json({ ok: false, error: "empty body" }, 400);
    if (!SOUND_TYPES.has(body.type)) return json({ ok: false, error: "unsupported audio type" }, 415);
    if (body.size > MAX_SOUND_BYTES) return json({ ok: false, error: "sound is larger than 20 MB" }, 413);
    const sound = {
      id: `snd-up-${nextSound++}`,
      name: url.searchParams.get("name") || "Sound",
      emoji: null,
      category: null,
      volume: 1,
      mode: "play" as const,
      durationMs: Math.min(60_000, Math.max(600, Math.round(body.size / 16))),
      file: `snd-up-${nextSound - 1}.wav`,
    };
    s.sounds.push(sound);
    changed();
    return json({ ok: true, sound });
  },
};
