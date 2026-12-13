import assert from "node:assert/strict";
import { test } from "node:test";
import { ICON_PATHS, type Discord, type Effect, type Meters, type Mix, type MixId, type State, type TalkTarget } from "@app/client";
import { brand } from "./generated/brand.ts";
import { dialCard, dialDelta, dialGauge, dialIcon, dialView, keyImage, meterPercent, mixMuteKeyView, muteKeyView, muteCommand, nextMix, sceneCommand, sceneKeyView, soundCommand, soundKeyImage, soundKeyView, statusImage, stopAllSoundsKeyView, listenCommand, listenKeyView, nextListen, pauseMediaCommand, pauseMediaKeyView, inspectorCommand, privacyCommand, privacyKeyView, noiseCommand, noiseKeyCard, noiseKeyImage, noiseKeyView, talkCommand, talkKeyCard, talkKeyImage, talkKeyView, keyCard, soundKeyCard, stateKeyCard, openUiCard, statusCard, talkMixes, talkSpec, talkIsLatchedHere, ALL_PUSH_TO_TALK, TalkGesture, type TalkSettings, TAP_MS, VIRTUAL_CHAT_UID, discordDeafenCommand, discordDeafenKeyView, discordDevicesCommand, discordDevicesKeyView, discordMuteCommand, discordMuteKeyView, resolveDiscordDevice } from "./view.ts";

const send = (volume: number, muted: boolean) => ({ volume, muted, pushToTalk: false });
const idle = { active: false, reasons: [] };
const noiseEffect: Effect = { id: "mic-noise", kind: "noiseSuppression", enabled: false, params: { strength: 0.7 }, status: { state: "off", latencyMs: 0, misses: 0 } };
const gainEffect: Effect = { id: "mic-gain", kind: "gain", enabled: true, params: { db: 0 } };

const state: State = {
	revision: 3,
	product: brand.pluginName,
	engine: { running: true, driverInstalled: true, sampleRate: 48000, xruns: 0, message: null },
	devices: { inputs: [], outputs: [], own: [], info: {}, icons: {} },
	selection: { micUid: null, personalOutputUid: null },
	mic: { enabled: true, ...idle },
	overrides: [],
	runningApps: [],
	dialMix: "chat",
	listen: "personal",
	hardwareVolume: "headphones",
	hardwareTarget: null,
	channels: [
		{
			id: "mic",
			name: "Mic",
			kind: "mic",
			muted: false,
			sends: { personal: send(1, false), chat: send(0.5, true), stream: send(0.25, false) },
			appearance: { icon: null, color: null },
			capture: idle,
			effects: [noiseEffect, gainEffect],
		},
		{
			id: "alerts",
			name: "Alerts",
			kind: "alerts",
			muted: false,
			sends: { personal: send(1, false), chat: send(1, true), stream: send(1, true) },
			appearance: { icon: null, color: null },
			capture: idle,
			effects: [],
		},
		{
			id: "music",
			name: "Music",
			kind: "app",
			muted: false,
			sends: { personal: send(1, false), chat: send(1, false), stream: send(1, false) },
			appearance: { icon: "music", color: "purple" },
			capture: idle,
			effects: [],
		},
	],
	mixes: [
		{ id: "personal", name: "Personal", volume: 1, muted: false, destination: "x", appearance: { icon: null, color: null }, hidden: false },
		{ id: "chat", name: "Chat", volume: 1, muted: true, destination: "y", appearance: { icon: null, color: null }, hidden: false },
		{ id: "stream", name: "Stream", volume: 1, muted: false, destination: "z", appearance: { icon: "bell", color: "red" }, hidden: false },
	],
	sounds: [
		{ id: "horn", name: "Air horn", emoji: "\u{1F4EF}", category: "Alerts", volume: 1, mode: "play", durationMs: 800, file: "horn.wav" },
		{ id: "intro", name: "Intro jingle for the stream", emoji: null, category: null, volume: 1, mode: "play", durationMs: 4000, file: "intro.wav" },
	],
	playing: [],
	talk: { active: null, mutedSpeech: false },
	privacy: { enabled: false, sceneId: null },
	mediaPause: { paused: [], skipped: [] },
	nowPlaying: { watching: false, players: [], updatedAt: 0 },
	discord: { status: "off", message: null, configured: false, inputId: null, outputId: null, inputDevices: [], outputDevices: [], mute: false, deaf: false },
	video: {
		enabled: true,
		...idle,
		canvas: { width: 1920, height: 1080, fps: 30 },
		outputWindow: { open: false },
		activeSceneId: "cam",
		scenes: [
			{ id: "cam", name: "Cam", layers: [] },
			{ id: "brb", name: "Be right back", layers: [] },
		],
		sources: [],
		cameras: [],
		displays: [],
		windows: [],
		images: [],
		permissions: { camera: "granted", screen: "granted" },
	},
};

test("nextMix cycles personal, chat, stream", () => {
	assert.equal(nextMix("personal"), "chat");
	assert.equal(nextMix("chat"), "stream");
	assert.equal(nextMix("stream"), "personal");
});

test("nextMix skips hidden mixes", () => {
	const mix = (id: MixId, hidden: boolean): Mix => ({ id, name: id, volume: 1, muted: false, destination: "", appearance: { icon: null, color: null }, hidden });
	const mixes = [mix("personal", false), mix("chat", true), mix("stream", false)];
	assert.equal(nextMix("personal", mixes), "stream");
	assert.equal(nextMix("stream", mixes), "personal");
	assert.equal(nextMix("chat", mixes), "stream");
	assert.equal(nextMix("personal", [mix("personal", false), mix("chat", true), mix("stream", true)]), "personal");
});

test("dialDelta scales ticks and clamps", () => {
	assert.equal(dialDelta(1), 0.02);
	assert.equal(dialDelta(-3), -0.06);
	assert.equal(dialDelta(100), 0.2);
	assert.equal(dialDelta(-100), -0.2);
	assert.equal(dialDelta(0), 0);
});

test("meterPercent maps dBFS to a bar", () => {
	assert.equal(meterPercent(undefined), 0);
	assert.equal(meterPercent([-120, -120]), 0);
	assert.equal(meterPercent([-30, -45]), 50);
	assert.equal(meterPercent([0, -10]), 100);
	assert.equal(meterPercent([6, 6]), 100);
});

test("a mute key on all mixes follows and toggles the channel mute", () => {
	const mic = state.channels.find((c) => c.id === "mic")!;
	const muted: State = { ...state, channels: state.channels.map((c) => (c.id === "mic" ? { ...c, muted: true } : c)) };
	assert.deepEqual(muteKeyView(state, { channel: "mic", mix: "all" }), { kind: "ready", title: "Mic", muted: false, icon: "mic" });
	assert.deepEqual(muteKeyView(muted, { channel: "mic", mix: "all" }), { kind: "ready", title: "Mic", muted: true, icon: "mic" });
	assert.deepEqual(muteKeyView(muted, { channel: "mic", mix: "chat" }), { kind: "ready", title: "Mic", muted: true, icon: "mic" });
	assert.deepEqual(muteKeyView(muted, { channel: "mic", mix: "personal" }), { kind: "ready", title: "Mic", muted: false, icon: "mic" });
	assert.deepEqual(muteCommand(mic, { mix: "all" }), { type: "setChannelMute", channel: "mic", muted: true });
	assert.deepEqual(muteCommand({ ...mic, muted: true }, { mix: "all" }), { type: "setChannelMute", channel: "mic", muted: false });
	assert.deepEqual(muteCommand(mic, { mix: "chat" }), { type: "setMute", channel: "mic", mix: "chat", muted: false });
	assert.deepEqual(muteCommand(mic, {}), { type: "setMute", channel: "mic", mix: "personal", muted: true });
});

test("mute key follows the send in its mix", () => {
	assert.deepEqual(muteKeyView(state, { channel: "mic", mix: "chat" }), { kind: "ready", title: "Mic", muted: true, icon: "mic" });
	assert.deepEqual(muteKeyView(state, { channel: "mic" }), { kind: "ready", title: "Mic", muted: false, icon: "mic" });
	assert.deepEqual(muteKeyView(state, { channel: "alerts", mix: "chat" }), { kind: "ready", title: "Alerts", muted: true, icon: "bell" });
	assert.deepEqual(muteKeyView(state, { channel: "music" }), { kind: "ready", title: "Music", muted: false, icon: "music" });
	assert.equal(muteKeyView(state, { channel: "gone", mix: "chat" }).kind, "missing");
	assert.equal(muteKeyView(null, { channel: "mic", mix: "chat" }).kind, "offline");
});

test("mix mute key follows the mix", () => {
	assert.deepEqual(mixMuteKeyView(state, { mix: "chat" }), { kind: "ready", title: "Chat", muted: true, icon: "mix" });
	assert.deepEqual(mixMuteKeyView(state, { mix: "stream" }), { kind: "ready", title: "Stream", muted: false, icon: "mix" });
	assert.equal(mixMuteKeyView(null, { mix: "chat" }).kind, "offline");
});

test("dial view uses the dial mix and its post-fader send meter", () => {
	const meters: Meters = {
		channels: { mic: [0, 0] },
		mixes: { personal: [-120, -120], chat: [-120, -120], stream: [-120, -120] },
		sends: { mic: { personal: [0, 0], chat: [-30, -60], stream: [0, 0] } },
		sounds: {},
		effects: {},
	};
	assert.deepEqual(dialView(state, meters, { channel: "mic" }), {
		kind: "ready",
		channel: "mic",
		title: "Mic",
		mixName: "Chat",
		percent: 50,
		muted: true,
		meter: 50,
		icon: "mic",
	});
	const ready = dialView(state, { ...meters, sends: {} }, { channel: "mic" });
	assert.equal(ready.kind === "ready" && ready.meter, 0);
	assert.equal(dialView(state, null, {}).kind, "missing");
	assert.equal(dialView(null, null, { channel: "mic" }).kind, "offline");
});

test("scene key highlights the active scene and follows renames", () => {
	assert.deepEqual(sceneKeyView(state, { scene: "cam" }), { kind: "ready", title: "Cam", state: 1 });
	assert.deepEqual(sceneKeyView(state, { scene: "brb" }), { kind: "ready", title: "Be right back", state: 0 });
	const renamed: State = { ...state, video: { ...state.video, scenes: [{ id: "cam", name: "Face", layers: [] }] } };
	assert.deepEqual(sceneKeyView(renamed, { scene: "cam" }), { kind: "ready", title: "Face", state: 1 });
});

test("scene key alerts on a removed scene, asks for one when unset, and is offline without state", () => {
	assert.equal(sceneKeyView(state, { scene: "gone" }).kind, "alert");
	assert.equal(sceneKeyView(state, {}).kind, "missing");
	assert.equal(sceneKeyView(null, { scene: "cam" }).kind, "offline");
});

test("scene press switches to the scene and is ignored when it is gone or offline", () => {
	assert.deepEqual(sceneCommand(state, { scene: "brb" }), { type: "setActiveScene", scene: "brb" });
	assert.equal(sceneCommand(state, { scene: "gone" }), null);
	assert.equal(sceneCommand(state, {}), null);
	assert.equal(sceneCommand(null, { scene: "brb" }), null);
});

test("status image colors follow the tone", () => {
	assert.match(decoded(statusImage("x", "alert")), /stroke="#ff5a5a" stroke-width="3"/);
	assert.match(decoded(statusImage("x")), /fill="#6b6b6b"/);
	assert.deepEqual(statusCard("offline"), { tone: "idle", art: { path: ICON_PATHS.block }, label: "offline" });
	assert.deepEqual(statusCard("Install", "warning"), { tone: "warning", art: { path: ICON_PATHS.warning }, label: "Install" });
});

function decoded(url: string): string {
	return decodeURIComponent(url.slice(url.indexOf(",") + 1));
}

test("key image is a card with the glyph and the name, no badge", () => {
	const view = muteKeyView(state, { channel: "music", mix: "personal" });
	assert.equal(view.kind, "ready");
	if (view.kind !== "ready") return;
	const svg = decoded(keyImage(view));
	assert.match(svg, /width="144" height="144"/);
	assert.match(svg, /<rect x="4" y="4" width="136" height="136" rx="20" fill="url\(#c\)" stroke="#3a3a3a" stroke-width="1"\/>/);
	assert.match(svg, /translate\(44 84\) scale\(0\.058333\d*\)" fill="#f2f2f2" d="/);
	assert.match(svg, /IBM Plex Sans/);
	assert.match(svg, />Music</);
	assert.doesNotMatch(svg, /MUTED/);
});

test("a muted key is the alert tone with the off glyph and a MUTED badge", () => {
	const view = muteKeyView(state, { channel: "mic", mix: "chat" });
	if (view.kind !== "ready") throw new Error("expected a ready view");
	assert.deepEqual(keyCard(view), { tone: "alert", art: { path: ICON_PATHS.mic_off }, label: "Mic", badge: "MUTED" });
	const svg = decoded(keyImage(view));
	assert.match(svg, />MUTED</);
	assert.match(svg, /stroke="#ff5a5a" stroke-width="3"/);
	assert.match(svg, /translate\(44 90\)/);
});

test("a muted mix key swaps the volume glyph", () => {
	const view = mixMuteKeyView(state, { mix: "chat" });
	if (view.kind !== "ready") throw new Error("expected a ready view");
	assert.deepEqual(keyCard(view).art, { path: ICON_PATHS.volume_off });
	assert.deepEqual(keyCard({ ...view, muted: false }).art, { path: ICON_PATHS.volume_up });
});

test("key image escapes and shortens long names", () => {
	const svg = decoded(keyImage({ kind: "ready", title: "A & B long channel name", muted: false, icon: "app" }));
	assert.match(svg, /A &amp; B long\u2026/);
});

test("dial icon is a light glyph, dimmed and crossed out while muted", () => {
	const view = dialView(state, null, { channel: "mic" });
	if (view.kind !== "ready") throw new Error("expected a ready view");
	const muted = decoded(dialIcon(view));
	assert.match(muted, /fill="#f2f2f2"/);
	assert.match(muted, /opacity="0.4"/);
	const open = decoded(dialIcon({ ...view, muted: false }));
	assert.doesNotMatch(open, /opacity|#ff5a5a/);
});

test("soundKeyView follows the playing list and reports missing sounds", () => {
	assert.deepEqual(soundKeyView(null, { sound: "horn" }), { kind: "offline" });
	assert.deepEqual(soundKeyView(state, {}), { kind: "missing", label: "Set sound" });
	assert.deepEqual(soundKeyView(state, { sound: "gone" }), { kind: "alert", label: "Missing" });
	assert.deepEqual(soundKeyView(state, { sound: "horn" }), { kind: "ready", name: "Air horn", emoji: "\u{1F4EF}", playing: false });
	assert.deepEqual(soundKeyView({ ...state, playing: ["horn"] }, { sound: "horn" }), { kind: "ready", name: "Air horn", emoji: "\u{1F4EF}", playing: true });
});

test("soundCommand plays the chosen sound only while connected and valid", () => {
	assert.deepEqual(soundCommand(state, { sound: "horn" }), { type: "playSound", sound: "horn" });
	assert.equal(soundCommand(state, { sound: "gone" }), null);
	assert.equal(soundCommand(state, {}), null);
	assert.equal(soundCommand(null, { sound: "horn" }), null);
});

test("sound key keeps the emoji in the glyph slot and goes live with PLAYING", () => {
	const view = { kind: "ready", name: "Air horn", emoji: "\u{1F4EF}", playing: false } as const;
	assert.deepEqual(soundKeyCard(view), { tone: "normal", art: { emoji: "\u{1F4EF}" }, label: "Air horn" });
	const idle = decoded(soundKeyImage(view));
	assert.match(idle, /font-size="50"[^>]*>\u{1F4EF}</u);
	assert.match(idle, />Air horn</);
	assert.doesNotMatch(idle, /PLAYING/);
	const playing = decoded(soundKeyImage({ ...view, playing: true }));
	assert.match(playing, />PLAYING</);
	assert.match(playing, /stroke="#3ddc84" stroke-width="3"/);
});

test("sound key falls back to the waveform, clips long names and escapes text", () => {
	const plain = decoded(soundKeyImage({ kind: "ready", name: "Intro jingle for the stream", emoji: null, playing: false }));
	assert.match(plain, /scale\(0\.058333\d*\)" fill="#f2f2f2" d="M285-240v-480h60v480h-60Z/);
	assert.match(plain, />Intro jing\u2026</);
	const tricky = decoded(soundKeyImage({ kind: "ready", name: "a<b&c", emoji: null, playing: false }));
	assert.match(tricky, />a&lt;b&amp;c</);
});

test("the stop key highlights while anything plays", () => {
	assert.deepEqual(stopAllSoundsKeyView(null), { kind: "offline" });
	assert.deepEqual(stopAllSoundsKeyView(state), { kind: "ready", title: "Stop all", state: 0 });
	assert.deepEqual(stopAllSoundsKeyView({ ...state, playing: ["horn"] }), { kind: "ready", title: "Stop all", state: 1 });
});

test("the pause media key toggles and highlights while something is paused", () => {
	const paused = { ...state, mediaPause: { paused: [{ bundleId: "com.spotify.client", name: "Spotify", how: "paused" as const }], skipped: [] } };
	assert.deepEqual(pauseMediaKeyView(null), { kind: "offline" });
	assert.deepEqual(pauseMediaKeyView(state), { kind: "ready", title: "Pause", state: 0 });
	assert.deepEqual(pauseMediaKeyView(paused), { kind: "ready", title: "Resume", state: 1 });
	assert.equal(pauseMediaCommand(null), null);
	assert.deepEqual(pauseMediaCommand(state), { type: "pauseMedia" });
	assert.deepEqual(pauseMediaCommand(paused), { type: "resumeMedia" });
});

test("nextListen cycles personal, chat, stream, none", () => {
	assert.equal(nextListen("personal"), "chat");
	assert.equal(nextListen("chat"), "stream");
	assert.equal(nextListen("stream"), "none");
	assert.equal(nextListen("none"), "personal");
});

test("a cycle key shows what is heard and steps to the next option", () => {
	assert.deepEqual(listenKeyView(state, {}), { kind: "ready", title: "Personal", state: 0 });
	const hearingChat: State = { ...state, listen: "chat" };
	assert.deepEqual(listenKeyView(hearingChat, { listen: "cycle" }), { kind: "ready", title: "Chat", state: 1 });
	assert.deepEqual(listenKeyView({ ...state, listen: "none" }, {}), { kind: "ready", title: "Off", state: 1 });
	assert.deepEqual(listenCommand(hearingChat, {}), { type: "setListen", listen: "stream" });
	assert.equal(listenKeyView(null, {}).kind, "offline");
	assert.equal(listenCommand(null, {}), null);
});

test("a fixed key sets its option and goes back to Personal when pressed again", () => {
	assert.deepEqual(listenKeyView(state, { listen: "stream" }), { kind: "ready", title: "Stream", state: 0 });
	assert.deepEqual(listenKeyView({ ...state, listen: "stream" }, { listen: "stream" }), { kind: "ready", title: "Stream", state: 1 });
	assert.deepEqual(listenCommand(state, { listen: "stream" }), { type: "setListen", listen: "stream" });
	assert.deepEqual(listenCommand({ ...state, listen: "stream" }, { listen: "stream" }), { type: "setListen", listen: "personal" });
	assert.deepEqual(listenCommand(state, { listen: "personal" }), { type: "setListen", listen: "personal" });
});

test("dial gauge arc follows the level and stops at the volume pointer", () => {
	const meterEnd = (url: string): string | undefined => /A46 46 0 0 1 ([\d. ]+)" fill="none" stroke="#3ddc84"/.exec(decoded(url))?.[1];
	assert.equal(meterEnd(dialGauge(60, 100, false)), meterEnd(dialGauge(60, 60, false)));
	assert.notEqual(meterEnd(dialGauge(60, 30, false)), meterEnd(dialGauge(60, 60, false)));
	assert.equal(meterEnd(dialGauge(60, 0, false)), undefined);
	assert.equal(meterEnd(dialGauge(60, 100, true)), undefined);
	assert.doesNotMatch(decoded(dialGauge(60, 100, false)), /#2f9bff/);
	assert.match(decoded(dialCard(true)), /#ff3c4e/);
	assert.doesNotMatch(decoded(dialCard(false)), /#ff3c4e/);
});

function withTalk(patch: Partial<State["talk"]>, privacyEnabled = false): State {
	return { ...state, talk: { ...state.talk, ...patch }, privacy: { ...state.privacy, enabled: privacyEnabled } };
}

// The shared state mutes the mic in Chat; this one leaves it open so the key is at rest.
const micOpen: State = { ...state, channels: state.channels.map((c) => (c.kind === "mic" ? { ...c, sends: { ...c.sends, chat: send(1, false) } } : c)) };

function withMicOpen(patch: Partial<State["talk"]>, privacyEnabled = false, pushToTalk: MixId[] = []): State {
	const channels = micOpen.channels.map((c) => {
		if (c.kind !== "mic") return c;
		const sends = { ...c.sends };
		for (const mix of pushToTalk) sends[mix] = { ...sends[mix], pushToTalk: true };
		return { ...c, sends };
	});
	return { ...micOpen, channels, talk: { ...micOpen.talk, ...patch }, privacy: { ...micOpen.privacy, enabled: privacyEnabled } };
}

test("talk modes map to the mixes they open and close", () => {
	assert.deepEqual(talkMixes(null, {}), { open: ["chat"], close: [] });
	assert.deepEqual(talkMixes(null, { mode: "call-only" }), { open: ["chat"], close: ["stream"] });
	assert.deepEqual(talkMixes(null, { mode: "stream-only" }), { open: ["stream"], close: ["chat"] });
	assert.deepEqual(talkMixes(null, { mode: "cough" }), { open: [], close: ["personal", "chat", "stream"] });
	assert.deepEqual(talkMixes(null, { mode: "custom", open: ["stream", "personal"], close: ["chat"] }), { open: ["personal", "stream"], close: ["chat"] });
	assert.deepEqual(talkMixes(null, { mode: "custom" }), { open: [], close: [] });
});

test("talk command carries the mixes and the latched flag", () => {
	assert.deepEqual(talkCommand({ mode: "call-only" }, talkSpec(null, { mode: "call-only" }), false), { type: "talk", open: ["chat"], close: ["stream"], latched: false });
	assert.deepEqual(talkCommand({}, talkSpec(null, {}), true), { type: "talk", open: ["chat"], close: [], latched: true });
});

test("talk key view follows the running talk, the rest state and the blink", () => {
	assert.equal(talkKeyView(null, {}).kind, "offline");
	assert.deepEqual(talkKeyView(micOpen, {}), { kind: "ready", label: "Call", status: "idle", warn: false });
	assert.deepEqual(talkKeyView(state, {}), { kind: "ready", label: "Call", status: "silent", warn: false });

	const active = withMicOpen({ active: { open: ["chat"], close: [], latched: false, target: { channel: "mic" } } });
	assert.deepEqual(talkKeyView(active, {}), { kind: "ready", label: "Call", status: "onAir", warn: false });
	assert.deepEqual(talkKeyView(active, { mode: "call-only" }), { kind: "ready", label: "Call only", status: "idle", warn: false });

	const pushToTalk = withMicOpen({}, false, ["chat"]);
	assert.deepEqual(talkKeyView(pushToTalk, {}), { kind: "ready", label: "Call", status: "silent", warn: false });
	assert.deepEqual(talkKeyView(withMicOpen({}, true), { mode: "stream-only" }), { kind: "ready", label: "Stream only", status: "silent", warn: false });
	assert.deepEqual(talkKeyView(pushToTalk, { mode: "cough" }), { kind: "ready", label: "Cough", status: "idle", warn: false });

	const speech = withMicOpen({ mutedSpeech: true }, false, ["chat"]);
	assert.deepEqual(talkKeyView(speech, {}, true), { kind: "ready", label: "Call", status: "silent", warn: true });
	assert.deepEqual(talkKeyView(speech, {}, false), { kind: "ready", label: "Call", status: "silent", warn: false });
});

test("talk command targets the chosen channel", () => {
	assert.deepEqual(talkCommand({ channel: "music" }, talkSpec(null, { channel: "music" }), false), { type: "talk", open: ["chat"], close: [], latched: false, target: { channel: "music" } });
	assert.deepEqual(talkCommand({ channel: ALL_PUSH_TO_TALK, mode: "call-only" }, talkSpec(null, { channel: ALL_PUSH_TO_TALK, mode: "call-only" }), true), { type: "talk", open: ["chat"], close: ["stream"], latched: true, target: "allPushToTalk" });
});

function withSends(channelId: string, patch: Partial<ReturnType<typeof send>>, base: State = micOpen): State {
	return { ...base, channels: base.channels.map((c) => (c.id === channelId ? { ...c, sends: { ...c.sends, chat: { ...c.sends.chat, ...patch } } } : c)) };
}

function talkingTo(target: TalkTarget): State {
	return { ...micOpen, talk: { ...micOpen.talk, active: { open: ["chat"], close: [], latched: false, target } } };
}

const statusOf = (s: State, settings: TalkSettings, blinkOn = false): string => {
	const view = talkKeyView(s, settings, blinkOn);
	return view.kind === "ready" ? view.status : view.kind;
};

const warnOf = (s: State, settings: TalkSettings): boolean => {
	const view = talkKeyView(s, settings, true);
	return view.kind === "ready" && view.warn;
};

test("talk key view is on air only for the target of the running talk", () => {
	const onMusic = talkingTo({ channel: "music" });
	assert.deepEqual(talkKeyView(onMusic, { channel: "music" }), { kind: "ready", label: "Music", status: "onAir", warn: false });
	assert.equal(statusOf(onMusic, {}), "idle");
	assert.equal(statusOf(onMusic, { channel: ALL_PUSH_TO_TALK }), "idle");

	const onMic = talkingTo({ channel: "mic" });
	assert.equal(statusOf(onMic, { channel: "mic" }), "onAir");
	assert.equal(statusOf(onMic, {}), "onAir");
	assert.equal(statusOf(onMic, { channel: "music" }), "idle");

	const onAll = talkingTo(ALL_PUSH_TO_TALK);
	assert.deepEqual(talkKeyView(onAll, { channel: ALL_PUSH_TO_TALK }), { kind: "ready", label: "All PTT", status: "onAir", warn: false });
	assert.equal(statusOf(onAll, {}), "idle");

	assert.deepEqual(talkKeyView(micOpen, { channel: "gone" }), { kind: "missing", label: "Set channel" });
});

test("talk key is silent at rest when every channel it reaches is silent in the opened mixes", () => {
	assert.equal(statusOf(withSends("music", { pushToTalk: true }), { channel: "music" }), "silent");
	// Privacy mutes the Mic only.
	assert.equal(statusOf(withTalk({}, true), { channel: "music" }), "idle");
	// The group is the Mic plus the channels with push-to-talk: an open Mic keeps it at rest.
	const group = withSends("music", { pushToTalk: true });
	assert.equal(statusOf(group, { channel: ALL_PUSH_TO_TALK }), "idle");
	const silentGroup = withSends("music", { pushToTalk: true }, withMicOpen({}, false, ["chat"]));
	assert.equal(statusOf(silentGroup, { channel: ALL_PUSH_TO_TALK }), "silent");
});

test("only a key that reaches the mic blinks the muted-speech warning", () => {
	const speech: State = { ...micOpen, talk: { ...micOpen.talk, mutedSpeech: true } };
	assert.equal(warnOf(speech, {}), true);
	assert.equal(warnOf(speech, { channel: ALL_PUSH_TO_TALK }), true);
	assert.equal(warnOf(speech, { channel: "music" }), false);
});

test("talk key card is live on air, alert when silent or muting speech, plain otherwise", () => {
	const onAir = talkKeyCard({ kind: "ready", label: "Call", status: "onAir", warn: false });
	assert.deepEqual(onAir, { tone: "live", art: { path: ICON_PATHS.mic }, label: "Call", badge: "ON AIR" });
	assert.match(decoded(talkKeyImage({ kind: "ready", label: "Call", status: "onAir", warn: false })), />ON AIR</);

	const silent = talkKeyCard({ kind: "ready", label: "Call", status: "silent", warn: false });
	assert.deepEqual(silent, { tone: "alert", art: { path: ICON_PATHS.mic_off }, label: "Call" });

	const idle = talkKeyCard({ kind: "ready", label: "Call only", status: "idle", warn: false });
	assert.deepEqual(idle, { tone: "normal", art: { path: ICON_PATHS.mic }, label: "Call only" });

	const warn = talkKeyCard({ kind: "ready", label: "Call", status: "silent", warn: true });
	assert.deepEqual(warn, { tone: "alert", art: { path: ICON_PATHS.mic_off }, label: "Call", badge: "MUTED" });
});

test("state key cards map each action to its glyph, tone and badge", () => {
	const view = (title: string, on: 0 | 1) => ({ kind: "ready", title, state: on }) as const;
	assert.deepEqual(stateKeyCard("listen", view("Chat", 1)), { tone: "accent", art: { path: ICON_PATHS.headphones }, label: "Chat" });
	assert.deepEqual(stateKeyCard("listen", view("Personal", 0)).tone, "normal");
	assert.deepEqual(stateKeyCard("scene", view("Cam", 1)), { tone: "accent", art: { path: ICON_PATHS.movie }, label: "Cam", badge: "LIVE" });
	assert.equal(stateKeyCard("scene", view("Cam", 0)).badge, undefined);
	assert.deepEqual(stateKeyCard("stop-sounds", view("Stop all", 1)), { tone: "alert", art: { path: ICON_PATHS.stop }, label: "Stop all" });
	assert.deepEqual(stateKeyCard("pause-media", view("Resume", 1)), { tone: "accent", art: { path: ICON_PATHS.play_arrow }, label: "Resume" });
	assert.deepEqual(stateKeyCard("pause-media", view("Pause", 0)), { tone: "normal", art: { path: ICON_PATHS.pause }, label: "Pause" });
	assert.deepEqual(stateKeyCard("privacy", view("Privacy", 1)), { tone: "alert", art: { path: ICON_PATHS.visibility_off }, label: "Privacy", badge: "ON" });
	assert.deepEqual(stateKeyCard("privacy", view("Privacy", 0)), { tone: "normal", art: { path: ICON_PATHS.visibility }, label: "Privacy" });
});

test("open key shows the tune glyph and the product name", () => {
	assert.deepEqual(openUiCard(), { tone: "normal", art: { path: ICON_PATHS.tune }, label: brand.pluginName });
});

test("the mic mute key blinks alert with a MUTED badge only while speech is muted", () => {
	const speech = withTalk({ mutedSpeech: true });
	const mic = { channel: "mic", mix: "personal" } as const;
	const on = muteKeyView(speech, mic, true);
	if (on.kind !== "ready") throw new Error("expected a ready view");
	assert.equal(on.speechMuted, true);
	assert.deepEqual(keyCard(on), { tone: "alert", art: { path: ICON_PATHS.mic }, label: "Mic", badge: "MUTED" });

	const off = muteKeyView(speech, mic, false);
	assert.equal(off.kind === "ready" && off.speechMuted, undefined);
	const quiet = muteKeyView(state, mic, true);
	assert.equal(quiet.kind === "ready" && quiet.speechMuted, undefined);
	const music = muteKeyView(speech, { channel: "music" }, true);
	assert.equal(music.kind === "ready" && music.speechMuted, undefined);
});

test("tap latches, hold stops on release", () => {
	let now = 1000;
	const gesture = new TalkGesture(() => now);
	assert.equal(gesture.down(false), "start");
	now += TAP_MS - 1;
	assert.equal(gesture.up(true), "latch");

	assert.equal(gesture.down(false), "start");
	now += TAP_MS;
	assert.equal(gesture.up(true), "stop");

	assert.equal(gesture.down(false), "start");
	now += 50;
	assert.equal(gesture.up(false), "stop");
});

test("the press that ends a latched talk stops it and ignores its release", () => {
	let now = 0;
	const gesture = new TalkGesture(() => now);
	assert.equal(gesture.down(true), "stop");
	now += 50;
	assert.equal(gesture.up(true), "none");
	assert.equal(gesture.up(true), "none");
	assert.equal(gesture.down(false), "start");
});

type NoisePatch = { enabled?: boolean } & Partial<NonNullable<Effect["status"]>>;

// The Mic chain with its noise suppression effect changed.
function withNoise({ enabled, ...status }: NoisePatch, chain: "default" | "reversed" | "without" = "default"): State {
	const changed: Effect = { ...noiseEffect, enabled: enabled ?? noiseEffect.enabled, status: { ...noiseEffect.status!, ...status } };
	const effects = chain === "without" ? [gainEffect] : chain === "reversed" ? [gainEffect, changed] : [changed, gainEffect];
	return { ...state, channels: state.channels.map((channel) => (channel.id === "mic" ? { ...channel, effects } : channel)) };
}

test("the noise key shows off, loading, on and failed", () => {
	assert.deepEqual(noiseKeyView(state), { kind: "ready", label: "Noise", status: "off" });
	assert.equal(noiseKeyView(null).kind, "offline");
	const loading = noiseKeyView(withNoise({ enabled: true, state: "loading" }));
	const idle = noiseKeyView(withNoise({ enabled: true, state: "off" }));
	assert.deepEqual(idle, loading, "turned on but the engine not reported yet counts as loading");
	const active = noiseKeyView(withNoise({ enabled: true, state: "active", latencyMs: 41 }));
	const failed = noiseKeyView(withNoise({ enabled: true, state: "failed" }));
	if (loading.kind !== "ready" || active.kind !== "ready" || failed.kind !== "ready") throw new Error("expected ready views");
	const art = { path: ICON_PATHS.graphic_eq };
	assert.deepEqual(noiseKeyCard(loading), { tone: "accent", art, label: "Noise", badge: "LOADING" });
	assert.deepEqual(noiseKeyCard(active), { tone: "live", art, label: "Noise", badge: "ON" });
	assert.deepEqual(noiseKeyCard(failed), { tone: "alert", art, label: "Noise", badge: "FAILED" });
	assert.deepEqual(noiseKeyCard({ kind: "ready", label: "Noise", status: "off" }), { tone: "normal", art, label: "Noise" });
	assert.match(noiseKeyImage(active), /^data:image\/svg\+xml/);
});

test("the noise command toggles the stored setting and a failed key turns it off first", () => {
	assert.deepEqual(noiseCommand(state), { type: "setNoiseSuppression", enabled: true });
	assert.deepEqual(noiseCommand(withNoise({ enabled: true, state: "active" })), { type: "setNoiseSuppression", enabled: false });
	assert.deepEqual(noiseCommand(withNoise({ enabled: true, state: "failed" })), { type: "setNoiseSuppression", enabled: false });
	assert.equal(noiseCommand(null), null);
});

test("the noise key and command follow the Mic chain whatever the order, and a chain without the effect shows off", () => {
	const reversed = withNoise({ enabled: true, state: "active" }, "reversed");
	assert.deepEqual(noiseKeyView(reversed), { kind: "ready", label: "Noise", status: "active" });
	assert.deepEqual(noiseCommand(reversed), { type: "setNoiseSuppression", enabled: false });
	const without = withNoise({}, "without");
	assert.deepEqual(noiseKeyView(without), { kind: "ready", label: "Noise", status: "off" });
	assert.deepEqual(noiseCommand(without), { type: "setNoiseSuppression", enabled: true });
});

test("a noise suppression effect on another channel does not move the noise key", () => {
	const elsewhere: State = {
		...state,
		channels: state.channels.map((channel) =>
			channel.id === "music" ? { ...channel, effects: [{ id: "music-noise", kind: "noiseSuppression", enabled: true, params: { strength: 1 }, status: { state: "active", latencyMs: 40, misses: 0 } }] } : channel,
		),
	};
	assert.deepEqual(noiseKeyView(elsewhere), { kind: "ready", label: "Noise", status: "off" });
});

test("privacy key and command toggle setPrivacy", () => {
	assert.deepEqual(privacyKeyView(state), { kind: "ready", title: "Privacy", state: 0 });
	const on = withTalk({}, true);
	assert.deepEqual(privacyKeyView(on), { kind: "ready", title: "Privacy", state: 1 });
	assert.deepEqual(privacyCommand(state), { type: "setPrivacy", enabled: true });
	assert.deepEqual(privacyCommand(on), { type: "setPrivacy", enabled: false });
	assert.equal(privacyKeyView(null).kind, "offline");
	assert.equal(privacyCommand(null), null);
});

test("inspector messages become core commands", () => {
	assert.deepEqual(inspectorCommand(state, { event: "setPushToTalk", enabled: true }), { type: "setPushToTalk", mix: "chat", enabled: true });
	assert.deepEqual(inspectorCommand(state, { event: "setPrivacyScene", sceneId: "brb" }), { type: "setPrivacyScene", sceneId: "brb" });
	assert.deepEqual(inspectorCommand(state, { event: "setPrivacyScene", sceneId: null }), { type: "setPrivacyScene", sceneId: null });
	assert.equal(inspectorCommand(state, { event: "setPrivacyScene", sceneId: "gone" }), null);
	assert.deepEqual(inspectorCommand(state, { event: "setPushToTalk", enabled: false, channel: "music" }), { type: "setPushToTalk", mix: "chat", enabled: false, channel: "music" });
	assert.equal(inspectorCommand(state, { event: "setPushToTalk", enabled: true, channel: "gone" }), null);
	assert.equal(inspectorCommand(state, { event: "getState" }), null);
	assert.equal(inspectorCommand(state, undefined), null);
	assert.equal(inspectorCommand(null, { event: "setPushToTalk", enabled: true }), null);
});

const connected: Discord = {
	status: "connected",
	message: null,
	configured: true,
	inputId: "in-default",
	outputId: "out-default",
	inputDevices: [
		{ id: "in-default", name: "Default" },
		{ id: "in-chat", name: "Virtual Chat" },
	],
	outputDevices: [
		{ id: "out-default", name: "Default" },
		{ id: "out-pods", name: "AirPods" },
	],
	mute: false,
	deaf: false,
};

function withDiscord(patch: Partial<Discord>): State {
	return { ...state, discord: { ...connected, ...patch }, devices: { ...state.devices, own: [{ uid: VIRTUAL_CHAT_UID, name: "Virtual Chat", direction: "input", present: true }] } };
}

test("a Discord device is matched by id, name or the own device's name", () => {
	const own = [{ uid: VIRTUAL_CHAT_UID, name: "Virtual Chat", direction: "input" as const, present: true }];
	assert.equal(resolveDiscordDevice("in-chat", connected.inputDevices, own), "in-chat");
	assert.equal(resolveDiscordDevice("virtual chat", connected.inputDevices, []), "in-chat");
	assert.equal(resolveDiscordDevice(VIRTUAL_CHAT_UID, connected.inputDevices, own), "in-chat");
	assert.equal(resolveDiscordDevice(VIRTUAL_CHAT_UID, connected.inputDevices, []), null);
	assert.equal(resolveDiscordDevice("gone", connected.inputDevices, own), null);
});

test("Discord keys wait with a status card until Discord is connected", () => {
	const off = withDiscord({ status: "off" });
	assert.deepEqual(discordDevicesKeyView(off, {}), { kind: "missing", label: "Discord off" });
	assert.deepEqual(discordMuteKeyView(withDiscord({ status: "connecting" })), { kind: "missing", label: "Connecting" });
	assert.deepEqual(discordDeafenKeyView(withDiscord({ status: "needsAuthorization" })), { kind: "warning", label: "Authorize" });
	assert.deepEqual(discordMuteKeyView(withDiscord({ status: "error" })), { kind: "warning", label: "Error" });
	assert.equal(discordDevicesKeyView(null, {}).kind, "offline");
	assert.equal(discordMuteKeyView(null).kind, "offline");
	assert.equal(discordDeafenKeyView(null).kind, "offline");
	assert.equal(discordDevicesCommand(off, {}), null);
	assert.equal(discordMuteCommand(off), null);
	assert.equal(discordDeafenCommand(off), null);
});

test("the Discord devices key defaults to Virtual Chat and is set when Discord uses the devices", () => {
	const idleView = withDiscord({});
	assert.deepEqual(discordDevicesKeyView(idleView, {}), { kind: "ready", title: "Discord", state: 0 });
	assert.deepEqual(discordDevicesCommand(idleView, {}), { type: "setDiscordDevices", input: VIRTUAL_CHAT_UID });
	const set = withDiscord({ inputId: "in-chat" });
	assert.deepEqual(discordDevicesKeyView(set, {}), { kind: "ready", title: "Discord", state: 1 });
	assert.deepEqual(discordDevicesKeyView(set, { output: "AirPods" }), { kind: "ready", title: "Discord", state: 0 });
	assert.deepEqual(discordDevicesKeyView(withDiscord({ inputId: "in-chat", outputId: "out-pods" }), { output: "out-pods" }), { kind: "ready", title: "Discord", state: 1 });
	assert.deepEqual(discordDevicesCommand(set, { input: "in-default", output: "out-pods" }), { type: "setDiscordDevices", input: "in-default", output: "out-pods" });
	assert.deepEqual(discordDevicesCommand(set, { input: "", output: "out-pods" }), { type: "setDiscordDevices", output: "out-pods" });
	assert.equal(discordDevicesCommand(set, { input: "", output: "" }), null);
	assert.deepEqual(discordDevicesKeyView(set, { input: "", output: "" }), { kind: "missing", label: "Set devices" });
});

test("Discord mute and deafen keys follow Discord and toggle it", () => {
	assert.deepEqual(discordMuteKeyView(withDiscord({})), { kind: "ready", title: "Mute", state: 0 });
	assert.deepEqual(discordMuteKeyView(withDiscord({ mute: true })), { kind: "ready", title: "Mute", state: 1 });
	assert.deepEqual(discordMuteCommand(withDiscord({})), { type: "setDiscordMute", muted: true });
	assert.deepEqual(discordMuteCommand(withDiscord({ mute: true })), { type: "setDiscordMute", muted: false });
	assert.deepEqual(discordDeafenKeyView(withDiscord({ deaf: true })), { kind: "ready", title: "Deafen", state: 1 });
	assert.deepEqual(discordDeafenCommand(withDiscord({})), { type: "setDiscordDeaf", deafened: true });
	assert.deepEqual(discordDeafenCommand(withDiscord({ deaf: true })), { type: "setDiscordDeaf", deafened: false });
});

test("Discord cards use the headset, mic and headphone glyphs with a badge while on", () => {
	assert.deepEqual(stateKeyCard("discord-devices", { kind: "ready", title: "Discord", state: 0 }), { tone: "normal", art: { path: ICON_PATHS.headset_mic }, label: "Discord" });
	assert.deepEqual(stateKeyCard("discord-devices", { kind: "ready", title: "Discord", state: 1 }), { tone: "accent", art: { path: ICON_PATHS.headset_mic }, label: "Discord", badge: "SET" });
	assert.deepEqual(stateKeyCard("discord-mute", { kind: "ready", title: "Mute", state: 0 }), { tone: "normal", art: { path: ICON_PATHS.mic }, label: "Mute" });
	assert.deepEqual(stateKeyCard("discord-mute", { kind: "ready", title: "Mute", state: 1 }), { tone: "alert", art: { path: ICON_PATHS.mic_off }, label: "Mute", badge: "MUTED" });
	assert.deepEqual(stateKeyCard("discord-deafen", { kind: "ready", title: "Deafen", state: 0 }), { tone: "normal", art: { path: ICON_PATHS.headphones }, label: "Deafen" });
	assert.deepEqual(stateKeyCard("discord-deafen", { kind: "ready", title: "Deafen", state: 1 }), { tone: "alert", art: { path: ICON_PATHS.volume_off }, label: "Deafen", badge: "DEAF" });
	assert.equal(statusCard("Discord off").tone, "idle");
});

function withPushToTalk(base: State, sends: Record<string, MixId[]>, hidden: MixId[] = []): State {
	const channels = base.channels.map((c) => {
		const next = { ...c.sends };
		for (const mix of sends[c.id] ?? []) next[mix] = { ...next[mix], pushToTalk: true };
		return { ...c, sends: next };
	});
	return { ...base, channels, mixes: base.mixes.map((m) => ({ ...m, hidden: hidden.includes(m.id) })) };
}

test("one mix opens the chosen mix and names the key after it", () => {
	assert.deepEqual(talkMixes(null, { mode: "one-mix", mix: "stream" }), { open: ["stream"], close: [] });
	assert.deepEqual(talkMixes(null, { mode: "one-mix" }), { open: ["chat"], close: [] });
	assert.deepEqual(talkKeyView(micOpen, { mode: "one-mix", mix: "stream" }), { kind: "ready", label: "Stream", status: "idle", warn: false });
	assert.deepEqual(talkKeyView(micOpen, { mode: "one-mix", mix: "personal", channel: "music" }), { kind: "ready", label: "Music", status: "idle", warn: false });
});

test("push-to-talk mixes open the visible ones the target has, computed from the state", () => {
	const s = withPushToTalk(micOpen, { mic: ["chat"], music: ["stream"], alerts: ["personal"] }, ["personal"]);
	assert.deepEqual(talkSpec(s, { mode: "ptt-mixes" }), { target: { channel: "mic" }, open: ["chat"], close: [] });
	assert.deepEqual(talkSpec(s, { mode: "ptt-mixes", channel: "music" }), { target: { channel: "music" }, open: ["stream"], close: [] });
	assert.deepEqual(talkSpec(s, { mode: "ptt-mixes", channel: ALL_PUSH_TO_TALK }), { target: ALL_PUSH_TO_TALK, open: ["chat", "stream"], close: [] });
	assert.deepEqual(talkSpec(s, { mode: "ptt-mixes", channel: "alerts" }).open, []);
	assert.deepEqual(talkCommand({ mode: "ptt-mixes", channel: ALL_PUSH_TO_TALK }, talkSpec(s, { mode: "ptt-mixes", channel: ALL_PUSH_TO_TALK }), true), {
		type: "talk",
		open: ["chat", "stream"],
		close: [],
		latched: true,
		target: ALL_PUSH_TO_TALK,
	});
	assert.deepEqual(talkKeyView(s, { mode: "ptt-mixes" }), { kind: "ready", label: "PTT mixes", status: "silent", warn: false });
	assert.deepEqual(talkKeyView(s, { mode: "ptt-mixes", channel: "music" }), { kind: "ready", label: "Music", status: "silent", warn: false });
});

test("a push-to-talk mixes key stays on air with the spec it sent when the mixes change", () => {
	const settings: TalkSettings = { mode: "ptt-mixes", channel: ALL_PUSH_TO_TALK };
	const before = withPushToTalk(micOpen, { mic: ["chat"] });
	const pressed = talkSpec(before, settings);
	const running: State = { ...before, talk: { ...before.talk, active: { ...pressed, latched: false } } };
	const changed = withPushToTalk(running, { music: ["stream"] });
	assert.equal(talkIsLatchedHere(changed, settings, pressed), false);
	assert.equal(statusOf(changed, settings), "idle");
	const view = talkKeyView(changed, settings, false, pressed);
	assert.equal(view.kind === "ready" && view.status, "onAir");
	const latched: State = { ...changed, talk: { ...changed.talk, active: { ...pressed, latched: true } } };
	assert.equal(talkIsLatchedHere(latched, settings, pressed), true);
});
