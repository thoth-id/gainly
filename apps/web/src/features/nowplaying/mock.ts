import type { Command, Player, State } from "@app/client";
import { fail, ok, type Outcome } from "../../mock/outcome.ts";
import type { MockFeature } from "../../mock/types.ts";

function fakePlayers(s: State): Player[] {
  const off = { volume: false, mute: false, skip: false, rate: false };
  const caps = { play: true, pause: true, next: true, previous: true, seek: true, ...off, skip: true };
  const tab = { ...caps, volume: true, mute: true, rate: true };
  const none = { play: false, pause: false, next: false, previous: false, seek: false, ...off };
  const base = { host: null, artworkUrl: null, rate: 1, volume: null, muted: null, hint: null } as const;
  const music = s.overrides.find((o) => o.bundleId === "com.apple.Music")?.channelId ?? null;
  return [
    { ...base, id: "com.apple.Music", source: "music", bundleId: "com.apple.Music", appName: "Music", title: "Paper Lanterns", artist: "Harbor Lights", album: "Quiet Streets", state: "playing", position: 163, duration: 242, channel: music, capabilities: caps },
    { ...base, id: "com.spotify.client", source: "spotify", bundleId: "com.spotify.client", appName: "Spotify", title: "Night Drive", artist: "Moon Harbor", album: null, state: "paused", position: 41, duration: 198, channel: s.overrides.find((o) => o.bundleId === "com.spotify.client")?.channelId ?? null, capabilities: caps },
    { ...base, id: "com.apple.Safari:12:1", source: "browser", bundleId: "com.apple.Safari", appName: "Safari", title: "Lo-fi beats to study to", artist: "Chill Channel", album: null, host: "www.youtube.com", volume: 0.8, muted: false, state: "playing", position: 1325, duration: null, channel: null, capabilities: { ...tab, next: false, previous: false, seek: false, skip: false } },
    { ...base, id: "com.apple.Safari:12:4", source: "browser", bundleId: "com.apple.Safari", appName: "Safari", title: "Episode 42: Release notes", artist: null, album: null, host: "podcasts.example.com", volume: 1, muted: true, state: "paused", position: 610, duration: 3600, channel: null, capabilities: { ...tab, next: false, previous: false } },
    { ...base, id: "com.google.Chrome", source: "browser", bundleId: "com.google.Chrome", appName: "Google Chrome", title: null, artist: null, album: null, state: "paused", position: 0, duration: null, channel: null, capabilities: none, hint: "notAsked" },
    { ...base, id: "com.brave.Browser", source: "browser", bundleId: "com.brave.Browser", appName: "Brave", title: null, artist: null, album: null, state: "paused", position: 0, duration: null, channel: null, capabilities: none, hint: "javascriptOff" },
    { ...base, id: "app:org.mozilla.firefox", source: "app", bundleId: "org.mozilla.firefox", appName: "Firefox", title: null, artist: null, album: null, state: "playing", position: 0, duration: null, channel: s.overrides.find((o) => o.bundleId === "org.mozilla.firefox")?.channelId ?? null, capabilities: none },
  ];
}

function applyMediaControl(s: State, c: Extract<Command, { type: "mediaControl" }>): Outcome {
  const player = s.nowPlaying.players.find((p) => p.id === c.player);
  if (!player) return fail(`unknown player: ${c.player}`);
  const needs = { play: "play", pause: "pause", next: "next", previous: "previous", seek: "seek", setVolume: "volume", setMuted: "mute", skip: "skip", setRate: "rate" } as const;
  if (!player.capabilities[needs[c.action]]) return fail(`this player cannot ${c.action}`);
  const elapsed = player.state === "playing" ? (Date.now() - s.nowPlaying.updatedAt) / 1000 : 0;
  const here = Math.min(player.duration ?? Infinity, player.position + elapsed * player.rate);
  const pausedAt = (position: number): void => {
    player.position = position;
  };
  switch (c.action) {
    case "play":
    case "pause":
      pausedAt(here);
      player.state = c.action === "play" ? "playing" : "paused";
      break;
    case "next":
    case "previous":
      pausedAt(0);
      break;
    case "seek":
      if (c.position === undefined || !Number.isFinite(c.position) || c.position < 0) return fail("position is out of range");
      pausedAt(c.position);
      break;
    case "setVolume":
      if (c.volume === undefined || !Number.isFinite(c.volume) || c.volume < 0 || c.volume > 1) return fail("volume is out of range");
      player.volume = c.volume;
      pausedAt(here);
      break;
    case "setMuted":
      if (c.muted === undefined) return fail("muted is out of range");
      player.muted = c.muted;
      pausedAt(here);
      break;
    case "skip":
      if (c.seconds === undefined || !Number.isFinite(c.seconds) || Math.abs(c.seconds) > 3600) return fail("seconds is out of range");
      pausedAt(Math.min(player.duration ?? Infinity, Math.max(0, here + c.seconds)));
      break;
    case "setRate":
      if (c.rate === undefined || !Number.isFinite(c.rate) || c.rate < 0.25 || c.rate > 4) return fail("rate is out of range");
      pausedAt(here);
      player.rate = c.rate;
      break;
  }
  // The real core reads every player again; here the others keep moving from the new time.
  for (const other of s.nowPlaying.players) {
    if (other !== player && other.state === "playing") other.position = Math.min(other.duration ?? Infinity, other.position + (Date.now() - s.nowPlaying.updatedAt) / 1000 * other.rate);
  }
  s.nowPlaying.updatedAt = Date.now();
  return ok;
}

export const nowplayingMock: MockFeature = {
  initial: () => ({ nowPlaying: { watching: false, players: [], updatedAt: 0 } }),
  apply(s, c) {
    switch (c.type) {
    case "watchNowPlaying":
      s.nowPlaying = c.enabled ? { watching: true, players: fakePlayers(s), updatedAt: Date.now() } : { watching: false, players: [], updatedAt: 0 };
      return ok;
    case "allowMediaAccess": {
      if (!s.nowPlaying.players.some((p) => p.bundleId === c.bundleId && p.hint === "notAsked")) return fail(`unknown player: ${c.bundleId}`);
      s.nowPlaying.players = s.nowPlaying.players.filter((p) => p.bundleId !== c.bundleId);
      s.nowPlaying.updatedAt = Date.now();
      return ok;
    }
    case "mediaControl":
      return applyMediaControl(s, c);
      default:
        return null;
    }
  },
};
