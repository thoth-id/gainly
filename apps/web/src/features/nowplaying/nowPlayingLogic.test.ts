import assert from "node:assert/strict";
import { test } from "node:test";
import { PRODUCT_NAME } from "../../generated/brand.ts";
import {
  artworkSrc,
  canPlayPause,
  channelSend,
  currentPosition,
  groupByApp,
  allowCommand,
  hintText,
  sectionPlayers,
  needsAccess,
  playPauseCommand,
  playerLabel,
  playerLines,
  progressOf,
  progressText,
  seekCommand,
  setSendMuteCommand,
  setSendVolumeCommand,
  skipCommand,
  mutedCommand,
  rateCommand,
  rateLabel,
  skipByCommand,
  volumeCommand,
} from "./nowPlayingLogic.ts";
import type { Player, State } from "@app/client";

function player(over: Partial<Player> = {}): Player {
  return {
    id: "com.apple.Music",
    source: "music",
    bundleId: "com.apple.Music",
    appName: "Music",
    title: "Song",
    artist: "Artist",
    album: "Album",
    host: null,
    artworkUrl: null,
    state: "playing",
    position: 10,
    duration: 100,
    rate: 1,
    volume: null,
    muted: null,
    channel: null,
    capabilities: { play: true, pause: true, next: true, previous: true, seek: true, volume: false, mute: false, skip: false, rate: false },
    hint: null,
    ...over,
  };
}

test("tab controls build their commands", () => {
  const p = player();
  assert.deepEqual(volumeCommand(p, 0.456), { type: "mediaControl", player: "com.apple.Music", action: "setVolume", volume: 0.46 });
  assert.equal(volumeCommand(p, 3).volume, 1);
  assert.equal(volumeCommand(p, -1).volume, 0);
  assert.deepEqual(mutedCommand(p, true), { type: "mediaControl", player: "com.apple.Music", action: "setMuted", muted: true });
  assert.deepEqual(skipByCommand(p, -10), { type: "mediaControl", player: "com.apple.Music", action: "skip", seconds: -10 });
  assert.deepEqual(rateCommand(p, 1.5), { type: "mediaControl", player: "com.apple.Music", action: "setRate", rate: 1.5 });
  assert.deepEqual([1, 1.25, 1.5, 2].map(rateLabel), ["1x", "1.25x", "1.5x", "2x"]);
});

test("the position moves on with the rate from the time the browser got the reading", () => {
  const p = player();
  assert.equal(currentPosition(p, 1_000, 1_000), 10);
  assert.equal(currentPosition(p, 1_000, 3_500), 12.5);
  assert.equal(currentPosition(player({ rate: 2 }), 1_000, 3_000), 14);
  assert.equal(currentPosition(player({ rate: 0 }), 1_000, 9_000), 10);
});

test("a paused player, a clock behind the reading and a missing reading do not move", () => {
  assert.equal(currentPosition(player({ state: "paused" }), 1_000, 9_000), 10);
  assert.equal(currentPosition(player(), 5_000, 1_000), 10);
  assert.equal(currentPosition(player(), 0, 9_000), 10);
});

test("the position stays inside the track, and a live stream has no end", () => {
  assert.equal(currentPosition(player({ position: 98 }), 0, 0), 98);
  assert.equal(currentPosition(player({ position: 98 }), 1_000, 11_000), 100);
  assert.equal(currentPosition(player({ duration: null, position: 98 }), 1_000, 11_000), 108);
});

test("progress is a fraction of the length, or none without one", () => {
  assert.equal(progressOf(25, 100), 0.25);
  assert.equal(progressOf(150, 100), 1);
  assert.equal(progressOf(-1, 100), 0);
  assert.equal(progressOf(5, null), null);
  assert.equal(progressOf(5, 0), null);
});

test("progress text reads position and length", () => {
  assert.equal(progressText(65, 200), "1:05 of 3:20");
  assert.equal(progressText(65, null), "1:05");
});

test("commands name the player and the action", () => {
  assert.deepEqual(playPauseCommand(player()), { type: "mediaControl", player: "com.apple.Music", action: "pause" });
  assert.deepEqual(playPauseCommand(player({ state: "paused" })), { type: "mediaControl", player: "com.apple.Music", action: "play" });
  assert.deepEqual(skipCommand(player(), "next"), { type: "mediaControl", player: "com.apple.Music", action: "next" });
  assert.deepEqual(seekCommand(player(), 61.23456), { type: "mediaControl", player: "com.apple.Music", action: "seek", position: 61.235 });
  assert.equal(seekCommand(player(), -3).position, 0);
});

test("play and pause follow what the player can do", () => {
  const caps = { play: false, pause: true, next: false, previous: false, seek: false };
  assert.equal(canPlayPause(player({ capabilities: caps })), true);
  assert.equal(canPlayPause(player({ capabilities: caps, state: "paused" })), false);
});

test("a track shows artist and album, a tab shows its host, an app shows nothing", () => {
  assert.deepEqual(playerLines(player()), { primary: "Song", secondary: "Artist · Album", meta: null });
  assert.deepEqual(playerLines(player({ album: null })), { primary: "Song", secondary: "Artist", meta: null });
  assert.deepEqual(playerLines(player({ artist: null, album: null, host: "youtube.com" })), { primary: "Song", secondary: null, meta: "youtube.com" });
  assert.deepEqual(playerLines(player({ title: null, artist: null, album: null })), { primary: null, secondary: null, meta: null });
  assert.equal(playerLabel(player()), "Song, Artist");
  assert.equal(playerLabel(player({ title: null, artist: null })), "Music");
});

test("players are grouped by app in the order listed", () => {
  const groups = groupByApp([
    player({ id: "a:1:1", bundleId: "a", appName: "A" }),
    player({ id: "b", bundleId: "b", appName: "B", channel: "app-1" }),
    player({ id: "a:1:2", bundleId: "a", appName: "A" }),
  ]);
  assert.deepEqual(groups.map((g) => [g.bundleId, g.players.map((p) => p.id), g.channel]), [
    ["a", ["a:1:1", "a:1:2"], null],
    ["b", ["b"], "app-1"],
  ]);
});

test("a hint uses the same words as Pause media", () => {
  assert.equal(
    hintText(player({ bundleId: "com.apple.Safari", appName: "Safari", hint: "javascriptOff" })),
    "To pause Safari, turn on Develop > Allow JavaScript from Apple Events in its menu bar.",
  );
  assert.equal(
    hintText(player({ bundleId: "com.google.Chrome", appName: "Chrome", hint: "notAllowed" })),
    "To pause Chrome, allow it under System Settings > Privacy & Security > Automation.",
  );
  assert.equal(hintText(player()), null);
});

test("the quick volume is the app channel's send in the Personal mix", () => {
  const send = (volume: number, muted: boolean) => ({ volume, muted });
  const state = {
    channels: [{ id: "app-1", name: "Music", sends: { personal: send(0.4, true), chat: send(1, false), stream: send(1, false) } }],
  } as unknown as State;
  const found = channelSend(state, { channel: "app-1" });
  assert.deepEqual([found?.channel.id, found?.volume, found?.muted], ["app-1", 0.4, true]);
  assert.equal(channelSend(state, { channel: null }), null);
  assert.equal(channelSend(state, { channel: "gone" }), null);
  assert.deepEqual(setSendVolumeCommand("app-1", 0.5), { type: "setVolume", channel: "app-1", mix: "personal", volume: 0.5 });
  assert.deepEqual(setSendMuteCommand("app-1", false), { type: "setMute", channel: "app-1", mix: "personal", muted: false });
});

test("only the core's own path and https addresses load as artwork", () => {
  assert.equal(artworkSrc("/artwork/ab12"), "/artwork/ab12");
  assert.equal(artworkSrc("https://i.scdn.co/a.jpg"), "https://i.scdn.co/a.jpg");
  assert.equal(artworkSrc("http://x.test/a.jpg"), null);
  assert.equal(artworkSrc("javascript:alert(1)"), null);
  assert.equal(artworkSrc(null), null);
});

test("an app macOS was not asked about offers the prompt and says why", () => {
  const safari = player({ bundleId: "com.apple.Safari", appName: "Safari", hint: "notAsked", state: "paused" });
  assert.equal(needsAccess(safari), true);
  assert.equal(needsAccess(player({ hint: "notAllowed" })), false);
  assert.equal(needsAccess(player()), false);
  assert.deepEqual(allowCommand(safari), { type: "allowMediaAccess", bundleId: "com.apple.Safari" });
  assert.match(hintText(safari) ?? "", new RegExp(`Safari is playing, but ${PRODUCT_NAME} has not been allowed to control it yet\\. Choose Allow access`));
});

test("players split into app groups, sound-only apps and hints", () => {
  const music = player();
  const tab = player({ id: "tab", source: "browser", bundleId: "com.apple.Safari", appName: "Safari" });
  const sound = player({ id: "ff", source: "app", bundleId: "org.mozilla.firefox", appName: "Firefox", title: null });
  const asked = player({ id: "chrome", source: "browser", bundleId: "com.google.Chrome", appName: "Chrome", hint: "notAsked" });
  const sections = sectionPlayers([music, sound, tab, asked]);
  assert.deepEqual(sections.groups.map((g) => g.bundleId), ["com.apple.Music", "com.apple.Safari"]);
  assert.deepEqual(sections.soundOnly.map((p) => p.id), ["ff"]);
  assert.deepEqual(sections.hints.map((p) => p.id), ["chrome"]);
});
