import { MIX_IDS, SILENCE_DB, clamp, dbToLevel, volumePercent, type Appearance, type Channel, type Command, type Listen, type Meters, type Mix, type MixId, type State, type VideoState, GLYPHS, type GlyphId, ICON_PATHS, type Discord, type DiscordDevice, type OwnDevice, type Effect, type TalkTarget, type TalkSpec, sameTalkSpec, visiblePushToTalkMixes } from "@app/client";
import { brand } from "./generated/brand.ts";

const DIAL_STEP = 0.02;
const MAX_DIAL_DELTA = 0.2;

export type ChannelSettings = {
	channel?: string;
	mix?: MixId;
};

// The Mute key mutes one send, or with "all" the whole channel in every mix.
export const ALL_MIXES = "all";

export type MuteSettings = {
	channel?: string;
	mix?: MixId | typeof ALL_MIXES;
};

// "mix" is the speaker of a whole-mix key; the rest are the channel's own glyph.
type KeyIcon = GlyphId | "mix";

export type KeyView =
	| { kind: "offline" }
	| { kind: "missing"; label: string }
	| { kind: "ready"; title: string; muted: boolean; icon: KeyIcon; speechMuted?: boolean };

export type SceneSettings = {
	scene?: string;
};

export type StateKeyView =
	| { kind: "offline" }
	| { kind: "missing"; label: string }
	| { kind: "alert"; label: string }
	| { kind: "warning"; label: string }
	| { kind: "ready"; title: string; state: 0 | 1 };

export type SoundSettings = {
	sound?: string;
};

export type SoundKeyView =
	| { kind: "offline" }
	| { kind: "missing"; label: string }
	| { kind: "alert"; label: string }
	| { kind: "ready"; name: string; emoji: string | null; playing: boolean };

type DialView =
	| { kind: "offline" }
	| { kind: "missing" }
	| {
			kind: "ready";
			channel: string;
			title: string;
			mixName: string;
			percent: number;
			muted: boolean;
			meter: number;
			icon: GlyphId;
	  };

// The dial cycles through the visible mixes. A dial that sits on a hidden mix moves on to the next visible one.
export function nextMix(mix: MixId, mixes: readonly Mix[] = []): MixId {
	const hidden = new Set(mixes.filter((m) => m.hidden).map((m) => m.id));
	const start = MIX_IDS.indexOf(mix);
	for (let step = 1; step <= MIX_IDS.length; step++) {
		const candidate = MIX_IDS[(start + step) % MIX_IDS.length];
		if (candidate && !hidden.has(candidate)) return candidate;
	}
	return mix;
}

export function dialDelta(ticks: number): number {
	return Math.round(clamp(ticks * DIAL_STEP, -MAX_DIAL_DELTA, MAX_DIAL_DELTA) * 1e4) / 1e4;
}

// Meters are peak dBFS, -120 for silence; the bar shows the top 60 dB.
export function meterPercent(peaks: [number, number] | undefined): number {
	const [left, right] = peaks ?? [SILENCE_DB, SILENCE_DB];
	const db = Math.max(left, right);
	return Math.round(dbToLevel(db) * 100);
}

export function findChannel(state: State, id: string | undefined): Channel | undefined {
	return id === undefined ? undefined : state.channels.find((c) => c.id === id);
}

export function findMix(state: State, id: MixId): Mix | undefined {
	return state.mixes.find((m) => m.id === id);
}

const CHANNEL_GLYPH: Record<Channel["kind"], GlyphId> = { mic: "mic", system: "monitor", alerts: "bell", soundboard: "waveform", app: "app" };

function look(appearance: Appearance, fallback: GlyphId): { icon: GlyphId } {
	return { icon: appearance.icon ?? fallback };
}

// blinkOn is the current half of the 500 ms blink; the mic key blinks red while the core hears speech that no mix plays.
export function muteKeyView(state: State | null, settings: MuteSettings, blinkOn = false): KeyView {
	if (!state) return { kind: "offline" };
	const channel = findChannel(state, settings.channel);
	if (!channel) return { kind: "missing", label: "Set channel" };
	const muted = settings.mix === ALL_MIXES ? channel.muted : channel.sends[settings.mix ?? "personal"].muted;
	const speechMuted = channel.kind === "mic" && state.talk.mutedSpeech && blinkOn;
	return { kind: "ready", title: channel.name, muted, ...look(channel.appearance, CHANNEL_GLYPH[channel.kind]), ...(speechMuted ? { speechMuted } : {}) };
}

export function muteCommand(channel: Channel, settings: MuteSettings): Command {
	if (settings.mix === ALL_MIXES) return { type: "setChannelMute", channel: channel.id, muted: !channel.muted };
	const mix = settings.mix ?? "personal";
	return { type: "setMute", channel: channel.id, mix, muted: !channel.sends[mix].muted };
}

export function mixMuteKeyView(state: State | null, settings: ChannelSettings): KeyView {
	if (!state) return { kind: "offline" };
	const mix = findMix(state, settings.mix ?? "personal");
	if (!mix) return { kind: "missing", label: "Set mix" };
	return { kind: "ready", title: mix.name, muted: mix.muted, icon: "mix" };
}

const LISTEN_ORDER: readonly Listen[] = ["personal", "chat", "stream", "none"];
const LISTEN_NAME: Record<Listen, string> = { personal: "Personal", chat: "Chat", stream: "Stream", none: "Off" };

export function nextListen(listen: Listen): Listen {
	return LISTEN_ORDER[(LISTEN_ORDER.indexOf(listen) + 1) % LISTEN_ORDER.length] ?? "personal";
}

// "cycle" (the default) steps through the options; a fixed option sets it, and pressing it again goes back to Personal.
export type ListenSettings = {
	listen?: Listen | "cycle";
};

// State 1 is the highlighted one: the headphones play something other than Personal (cycle key),
// or the key's own option is the one being heard (fixed key).
export function listenKeyView(state: State | null, settings: ListenSettings): StateKeyView {
	if (!state) return { kind: "offline" };
	const target = settings.listen ?? "cycle";
	if (target === "cycle") return { kind: "ready", title: LISTEN_NAME[state.listen], state: state.listen === "personal" ? 0 : 1 };
	return { kind: "ready", title: LISTEN_NAME[target], state: state.listen === target ? 1 : 0 };
}

export function listenCommand(state: State | null, settings: ListenSettings): Command | null {
	if (!state) return null;
	const target = settings.listen ?? "cycle";
	if (target === "cycle") return { type: "setListen", listen: nextListen(state.listen) };
	return { type: "setListen", listen: state.listen === target && target !== "personal" ? "personal" : target };
}

export function sceneKeyView(state: State | null, settings: SceneSettings): StateKeyView {
	if (!state) return { kind: "offline" };
	if (settings.scene === undefined) return { kind: "missing", label: "Set scene" };
	const scene = findScene(state.video, settings.scene);
	if (!scene) return { kind: "alert", label: "Missing" };
	return { kind: "ready", title: scene.name, state: state.video.activeSceneId === scene.id ? 1 : 0 };
}

export function sceneCommand(state: State | null, settings: SceneSettings): Command | null {
	if (!state) return null;
	const scene = findScene(state.video, settings.scene);
	return scene ? { type: "setActiveScene", scene: scene.id } : null;
}

export function soundKeyView(state: State | null, settings: SoundSettings): SoundKeyView {
	if (!state) return { kind: "offline" };
	if (settings.sound === undefined) return { kind: "missing", label: "Set sound" };
	const sound = state.sounds.find((s) => s.id === settings.sound);
	if (!sound) return { kind: "alert", label: "Missing" };
	return { kind: "ready", name: sound.name, emoji: sound.emoji, playing: state.playing.includes(sound.id) };
}

export function soundCommand(state: State | null, settings: SoundSettings): Command | null {
	if (!state) return null;
	const sound = state.sounds.find((s) => s.id === settings.sound);
	return sound ? { type: "playSound", sound: sound.id } : null;
}

export function stopAllSoundsKeyView(state: State | null): StateKeyView {
	if (!state) return { kind: "offline" };
	return { kind: "ready", title: "Stop all", state: state.playing.length > 0 ? 1 : 0 };
}

export function pauseMediaKeyView(state: State | null): StateKeyView {
	if (!state) return { kind: "offline" };
	const paused = state.mediaPause.paused.length > 0;
	return { kind: "ready", title: paused ? "Resume" : "Pause", state: paused ? 1 : 0 };
}

export function pauseMediaCommand(state: State | null): Command | null {
	if (!state) return null;
	return state.mediaPause.paused.length > 0 ? { type: "resumeMedia" } : { type: "pauseMedia" };
}

function findScene(video: VideoState, id: string | undefined): VideoState["scenes"][number] | undefined {
	return id === undefined ? undefined : video.scenes.find((s) => s.id === id);
}

export function dialView(state: State | null, meters: Meters | null, settings: ChannelSettings): DialView {
	if (!state) return { kind: "offline" };
	const channel = findChannel(state, settings.channel);
	const mix = findMix(state, state.dialMix);
	if (!channel || !mix) return { kind: "missing" };
	const send = channel.sends[state.dialMix];
	return {
		kind: "ready",
		channel: channel.id,
		title: channel.name,
		mixName: mix.name,
		percent: volumePercent(send.volume),
		muted: send.muted,
		meter: meterPercent(meters?.sends?.[channel.id]?.[state.dialMix]),
		...look(channel.appearance, CHANNEL_GLYPH[channel.kind]),
	};
}

const BACKGROUND = "#000000";
const INK = "#0b0b0b";
const LIGHT = "#f2f2f2";
const FONT = "'IBM Plex Sans', Helvetica, Arial, sans-serif";

function svgDataUrl(svg: string): string {
	return `data:image/svg+xml;charset=utf8,${encodeURIComponent(svg)}`;
}

// A filled glyph from the generated icons (a 960 unit box with negative y), drawn size by size at x, y.
function glyphMarkup(path: string, x: number, y: number, size: number, fill: string): string {
	return `<path transform="translate(${x} ${y + size}) scale(${size / 960})" fill="${fill}" d="${path}"/>`;
}

function iconMarkup(icon: GlyphId, size: number, muted: boolean): string {
	const art = glyphMarkup(GLYPHS[icon], 0, 0, size, LIGHT);
	if (!muted) return art;
	const a = size * 0.14;
	const b = size - a;
	return (
		`<g opacity="0.4">${art}</g>` +
		`<path d="M${a} ${a}L${b} ${b}" stroke="${BACKGROUND}" stroke-width="${size * 0.1}" stroke-linecap="round"/>` +
		`<path d="M${a} ${a}L${b} ${b}" stroke="#ff5a5a" stroke-width="${size * 0.055}" stroke-linecap="round"/>`
	);
}

const KEY_LABEL_CHARS = 11;

function clip(text: string, max: number): string {
	const chars = [...text];
	return chars.length <= max ? text : `${chars.slice(0, max - 1).join("")}\u2026`;
}

type KeyTone = "normal" | "alert" | "live" | "accent" | "idle" | "warning";

const TONE_COLOR: Record<KeyTone, string> = {
	normal: LIGHT,
	alert: "#ff5a5a",
	live: "#3ddc84",
	accent: "#4aa8ff",
	idle: "#6b6b6b",
	warning: "#e0a040",
};

const CARD_LABEL_COLOR = "#cfcfcf";
const IDLE_LABEL_COLOR = "#9a9a9a";
const CARD_STROKE = "#3a3a3a";

type KeyCard = {
	tone: KeyTone;
	art: { path: string } | { emoji: string };
	label: string;
	badge?: string;
};

function labelColor(tone: KeyTone): string {
	if (tone === "normal") return CARD_LABEL_COLOR;
	return tone === "idle" ? IDLE_LABEL_COLOR : TONE_COLOR[tone];
}

export function cardImage(card: KeyCard): string {
	const color = TONE_COLOR[card.tone];
	const framed = card.tone !== "normal" && card.tone !== "idle";
	const stroke = framed ? `stroke="${color}" stroke-width="3"` : `stroke="${CARD_STROKE}" stroke-width="1"`;
	const bottom = card.badge ? 90 : 84;
	const art =
		"emoji" in card.art
			? `<text x="72" y="${bottom - 28}" font-size="50" fill="${color}" text-anchor="middle" dominant-baseline="central">${escapeXml(card.art.emoji)}</text>`
			: `<path transform="translate(44 ${bottom}) scale(${56 / 960})" fill="${color}" d="${card.art.path}"/>`;
	const pill = card.badge ? Math.max(64, [...card.badge].length * 9 + 10) : 0;
	const badge = card.badge
		? `<rect x="${72 - pill / 2}" y="12" width="${pill}" height="20" rx="10" fill="${color}"/>` +
			`<text x="72" y="27" font-family="${FONT}" font-size="13" font-weight="700" fill="${INK}" text-anchor="middle">${escapeXml(card.badge)}</text>`
		: "";
	const svg =
		`<svg xmlns="http://www.w3.org/2000/svg" width="144" height="144" viewBox="0 0 144 144">` +
		`<defs><linearGradient id="c" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#1c1c1c"/><stop offset="1" stop-color="#0e0e0e"/></linearGradient></defs>` +
		`<rect width="144" height="144" fill="${BACKGROUND}"/>` +
		`<rect x="4" y="4" width="136" height="136" rx="20" fill="url(#c)" ${stroke}/>` +
		art +
		badge +
		`<text x="72" y="118" font-family="${FONT}" font-size="20" font-weight="600" fill="${labelColor(card.tone)}" text-anchor="middle">${escapeXml(clip(card.label, KEY_LABEL_CHARS))}</text>` +
		`</svg>`;
	return svgDataUrl(svg);
}

const MUTED_GLYPH: Partial<Record<GlyphId, string>> = { mic: ICON_PATHS.mic_off, speaker: ICON_PATHS.volume_off };

function keyGlyph(icon: KeyIcon, muted: boolean): string {
	if (icon === "mix") return muted ? ICON_PATHS.volume_off : ICON_PATHS.volume_up;
	return (muted ? MUTED_GLYPH[icon] : undefined) ?? GLYPHS[icon];
}

export function keyCard(view: Extract<KeyView, { kind: "ready" }>): KeyCard {
	const alert = view.muted || view.speechMuted === true;
	return { tone: alert ? "alert" : "normal", art: { path: keyGlyph(view.icon, view.muted) }, label: view.title, ...(alert ? { badge: "MUTED" } : {}) };
}

export function keyImage(view: Extract<KeyView, { kind: "ready" }>): string {
	return cardImage(keyCard(view));
}

export function soundKeyCard(view: Extract<SoundKeyView, { kind: "ready" }>): KeyCard {
	const art = view.emoji ? { emoji: view.emoji } : { path: GLYPHS.waveform };
	return { tone: view.playing ? "live" : "normal", art, label: view.name, ...(view.playing ? { badge: "PLAYING" } : {}) };
}

export function soundKeyImage(view: Extract<SoundKeyView, { kind: "ready" }>): string {
	return cardImage(soundKeyCard(view));
}

export type StateKeyKind = "listen" | "scene" | "stop-sounds" | "pause-media" | "privacy" | "discord-devices" | "discord-mute" | "discord-deafen";

export function stateKeyCard(kind: StateKeyKind, view: Extract<StateKeyView, { kind: "ready" }>): KeyCard {
	const on = view.state === 1;
	const label = view.title;
	switch (kind) {
		case "listen":
			return { tone: on ? "accent" : "normal", art: { path: ICON_PATHS.headphones }, label };
		case "scene":
			return { tone: on ? "accent" : "normal", art: { path: ICON_PATHS.movie }, label, ...(on ? { badge: "LIVE" } : {}) };
		case "stop-sounds":
			return { tone: on ? "alert" : "normal", art: { path: ICON_PATHS.stop }, label };
		case "pause-media":
			return { tone: on ? "accent" : "normal", art: { path: on ? ICON_PATHS.play_arrow : ICON_PATHS.pause }, label };
		case "privacy":
			return { tone: on ? "alert" : "normal", art: { path: on ? ICON_PATHS.visibility_off : ICON_PATHS.visibility }, label, ...(on ? { badge: "ON" } : {}) };
		case "discord-devices":
			return { tone: on ? "accent" : "normal", art: { path: ICON_PATHS.headset_mic }, label, ...(on ? { badge: "SET" } : {}) };
		case "discord-mute":
			return { tone: on ? "alert" : "normal", art: { path: on ? ICON_PATHS.mic_off : ICON_PATHS.mic }, label, ...(on ? { badge: "MUTED" } : {}) };
		case "discord-deafen":
			return { tone: on ? "alert" : "normal", art: { path: on ? ICON_PATHS.volume_off : ICON_PATHS.headphones }, label, ...(on ? { badge: "DEAF" } : {}) };
	}
}

export function stateKeyImage(kind: StateKeyKind, view: Extract<StateKeyView, { kind: "ready" }>): string {
	return cardImage(stateKeyCard(kind, view));
}

export function openUiCard(): KeyCard {
	return { tone: "normal", art: { path: ICON_PATHS.tune }, label: brand.pluginName };
}

export function openUiImage(): string {
	return cardImage(openUiCard());
}

export function dialIcon(view: Extract<DialView, { kind: "ready" }>): string {
	const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24">${iconMarkup(view.icon, 24, view.muted)}</svg>`;
	return svgDataUrl(svg);
}

const DIAL_METER_COLOR = "#3ddc84";
const DIAL_MUTED_COLOR = "#6b6b6b";
const DIAL_ALERT_COLOR = "#ff3c4e";

export function dialCard(muted: boolean): string {
	const frame = muted ? `<rect x="1" y="1" width="190" height="90" rx="11" fill="none" stroke="${DIAL_ALERT_COLOR}" stroke-width="2"/>` : "";
	const svg =
		`<svg xmlns="http://www.w3.org/2000/svg" width="192" height="92" viewBox="0 0 192 92">` +
		`<defs><linearGradient id="g" x1="1" y1="0" x2="0" y2="0"><stop offset="0" stop-color="#000" stop-opacity="0"/><stop offset="1" stop-color="#000" stop-opacity="0.35"/></linearGradient></defs>` +
		`<rect x="0.5" y="0.5" width="191" height="91" rx="11.5" fill="#141414" stroke="#3a3a3a"/>` +
		`<rect x="0.5" y="0.5" width="191" height="91" rx="11.5" fill="url(#g)"/>` +
		frame +
		`</svg>`;
	return svgDataUrl(svg);
}

// The gauge is a half knob at the bottom of a 130 x 52 box with an arc above it. Fractions 0..1
// map to angles from -GAUGE_SPAN to +GAUGE_SPAN degrees around the top of the knob.
const GAUGE_CX = 65;
const GAUGE_CY = 61;
const GAUGE_SPAN = 64;
const ARC_R = 46;
const TICKS = 9;

function gaugePoint(fraction: number, r: number): string {
	const angle = ((-GAUGE_SPAN + 2 * GAUGE_SPAN * clamp(fraction, 0, 1)) * Math.PI) / 180;
	return `${(GAUGE_CX + r * Math.sin(angle)).toFixed(2)} ${(GAUGE_CY - r * Math.cos(angle)).toFixed(2)}`;
}

function gaugeArc(from: number, to: number, r: number, color: string, width: number): string {
	if (to <= from) return "";
	return `<path d="M${gaugePoint(from, r)}A${r} ${r} 0 0 1 ${gaugePoint(to, r)}" fill="none" stroke="${color}" stroke-width="${width}" stroke-linecap="round"/>`;
}

// The knob pointer shows the volume; the arc shows only the post-fader level, so it never passes the pointer.
export function dialGauge(percent: number, meter: number, muted: boolean): string {
	const volume = clamp(percent, 0, 100) / 100;
	const level = Math.min(clamp(meter, 0, 100) / 100, volume);
	let ticks = "";
	for (let i = 0; i < TICKS; i++) {
		const f = i / (TICKS - 1);
		ticks += `<path d="M${gaugePoint(f, 53)}L${gaugePoint(f, i % 2 === 0 ? 58 : 56)}"/>`;
	}
	const svg =
		`<svg xmlns="http://www.w3.org/2000/svg" width="130" height="52" viewBox="0 0 130 52">` +
		`<defs>` +
		`<linearGradient id="k" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#5a5a5a"/><stop offset="1" stop-color="#2c2c2c"/></linearGradient>` +
		`<linearGradient id="e" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#7a7a7a"/><stop offset="1" stop-color="#3a3a3a"/></linearGradient>` +
		`</defs>` +
		`<g stroke="#8a8a8a" stroke-width="2" stroke-linecap="round">${ticks}</g>` +
		gaugeArc(0, 1, ARC_R, "rgba(0,0,0,0.4)", 4) +
		(muted ? "" : gaugeArc(0, level, ARC_R, DIAL_METER_COLOR, 4)) +
		`<circle cx="${GAUGE_CX}" cy="${GAUGE_CY}" r="39" fill="none" stroke="#000" stroke-opacity="0.4" stroke-width="4"/>` +
		`<circle cx="${GAUGE_CX}" cy="${GAUGE_CY}" r="36.5" fill="url(#k)" stroke="url(#e)"/>` +
		`<path d="M${gaugePoint(volume, 18)}L${gaugePoint(volume, 31)}" stroke="${muted ? DIAL_MUTED_COLOR : "#ffffff"}" stroke-width="4" stroke-linecap="round"/>` +
		`</svg>`;
	return svgDataUrl(svg);
}

export type StatusTone = "idle" | "alert" | "warning";

export function statusCard(label: string, tone: StatusTone = "idle"): KeyCard {
	return { tone, art: { path: tone === "idle" ? ICON_PATHS.block : ICON_PATHS.warning }, label };
}

export function statusImage(label: string, tone: StatusTone = "idle"): string {
	return cardImage(statusCard(label, tone));
}

function escapeXml(text: string): string {
	return text.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c] ?? c);
}

type TalkMode = "ptt-call" | "call-only" | "stream-only" | "cough" | "ptt-mixes" | "one-mix" | "custom";

// Value of the channel setting that targets the Mic and every channel with push-to-talk; an absent setting is the Mic.
export const ALL_PUSH_TO_TALK = "allPushToTalk";

export type TalkSettings = {
	channel?: string;
	mode?: TalkMode;
	mix?: MixId;
	latch?: boolean;
	open?: MixId[];
	close?: MixId[];
};

const MIX_NAME: Record<MixId, string> = { personal: "Personal", chat: "Chat", stream: "Stream" };

const TALK_LABEL: Record<TalkMode, string> = {
	"ptt-call": "Call",
	"call-only": "Call only",
	"stream-only": "Stream only",
	cough: "Cough",
	"ptt-mixes": "PTT mixes",
	"one-mix": "Talk",
	custom: "Talk",
};

// The mixes a press opens and closes. "ptt-mixes" depends on the state, so it is computed at press.
export function talkMixes(state: State | null, settings: TalkSettings): Pick<TalkSpec, "open" | "close"> {
	switch (settings.mode ?? "ptt-call") {
		case "ptt-call":
			return { open: ["chat"], close: [] };
		case "call-only":
			return { open: ["chat"], close: ["stream"] };
		case "stream-only":
			return { open: ["stream"], close: ["chat"] };
		case "cough":
			return { open: [], close: [...MIX_IDS] };
		case "ptt-mixes":
			return { open: state ? visiblePushToTalkMixes(state, talkTarget(state, settings)) : [], close: [] };
		case "one-mix":
			return { open: [settings.mix ?? "chat"], close: [] };
		case "custom":
			return { open: MIX_IDS.filter((m) => settings.open?.includes(m)), close: MIX_IDS.filter((m) => settings.close?.includes(m)) };
	}
}

export function talkSpec(state: State | null, settings: TalkSettings): TalkSpec {
	return { ...talkMixes(state, settings), target: talkTarget(state, settings) };
}

export function talkLatchEnabled(settings: TalkSettings): boolean {
	return settings.latch !== false;
}

function sameMixes(a: readonly MixId[], b: readonly MixId[]): boolean {
	return a.length === b.length && a.every((m) => b.includes(m));
}

function findMic(state: State): Channel | undefined {
	return state.channels.find((c) => c.kind === "mic");
}

// The channels this key's talk reaches; undefined when the chosen channel is gone.
function talkChannels(state: State, settings: TalkSettings): Channel[] | undefined {
	const mic = findMic(state);
	const own = mic ? [mic] : [];
	if (settings.channel === undefined || settings.channel === mic?.id) return own;
	if (settings.channel === ALL_PUSH_TO_TALK) {
		return [...own, ...state.channels.filter((c) => c !== mic && MIX_IDS.some((mix) => c.sends[mix].pushToTalk))];
	}
	const channel = findChannel(state, settings.channel);
	return channel && [channel];
}

// The target as the core reports it in talk.active.
function talkTarget(state: State | null, settings: TalkSettings): TalkTarget {
	if (settings.channel === ALL_PUSH_TO_TALK) return ALL_PUSH_TO_TALK;
	return { channel: settings.channel ?? (state && findMic(state)?.id) ?? "mic" };
}

// On air when the running talk is the one this key last sent (its ptt-mixes may have changed since) or the one it would send now.
function talkIsActive(state: State, settings: TalkSettings, pressed?: TalkSpec): boolean {
	const active = state.talk.active;
	if (active === null) return false;
	return (pressed !== undefined && sameTalkSpec(active, pressed)) || sameTalkSpec(active, talkSpec(state, settings));
}

export function talkIsLatchedHere(state: State | null, settings: TalkSettings, pressed?: TalkSpec): boolean {
	return state !== null && talkIsActive(state, settings, pressed) && state.talk.active?.latched === true;
}

// The mic is the default target, so a key without a channel sends none.
export function talkCommand(settings: TalkSettings, spec: TalkSpec, latched: boolean): Command {
	const { open, close } = spec;
	if (settings.channel === undefined) return { type: "talk", open, close, latched };
	return { type: "talk", open, close, latched, target: spec.target };
}

// At rest every channel this key reaches is silent in every mix it opens: stored mute, push-to-talk or Privacy (Mic only).
function silentAtRest(state: State, channels: readonly Channel[], open: readonly MixId[]): boolean {
	if (channels.length === 0 || open.length === 0) return false;
	return channels.every((c) => open.every((mix) => (c.kind === "mic" && state.privacy.enabled) || c.sends[mix].pushToTalk || c.sends[mix].muted));
}

export type TalkKeyView =
	| { kind: "offline" }
	| { kind: "missing"; label: string }
	| { kind: "ready"; label: string; status: "onAir" | "silent" | "idle"; warn: boolean };

function talkLabel(settings: TalkSettings, channels: readonly Channel[]): string {
	if (settings.channel === ALL_PUSH_TO_TALK) return "All PTT";
	const channel = channels[0];
	if (channel && channel.kind !== "mic") return channel.name;
	const mode = settings.mode ?? "ptt-call";
	return mode === "one-mix" ? MIX_NAME[settings.mix ?? "chat"] : TALK_LABEL[mode];
}

// The muted-speech warning is the Mic's, so only a key that reaches the Mic blinks it.
export function talkKeyView(state: State | null, settings: TalkSettings, blinkOn = false, pressed?: TalkSpec): TalkKeyView {
	if (!state) return { kind: "offline" };
	const channels = talkChannels(state, settings);
	if (!channels) return { kind: "missing", label: "Set channel" };
	const label = talkLabel(settings, channels);
	const warn = state.talk.mutedSpeech && blinkOn && channels.some((c) => c.kind === "mic");
	if (talkIsActive(state, settings, pressed)) return { kind: "ready", label, status: "onAir", warn };
	return { kind: "ready", label, status: silentAtRest(state, channels, talkMixes(state, settings).open) ? "silent" : "idle", warn };
}

export function talkKeyCard(view: Extract<TalkKeyView, { kind: "ready" }>): KeyCard {
	const art = { path: view.status === "silent" || view.warn ? ICON_PATHS.mic_off : ICON_PATHS.mic };
	if (view.warn) return { tone: "alert", art, label: view.label, badge: "MUTED" };
	if (view.status === "onAir") return { tone: "live", art, label: view.label, badge: "ON AIR" };
	return { tone: view.status === "silent" ? "alert" : "normal", art, label: view.label };
}

export function talkKeyImage(view: Extract<TalkKeyView, { kind: "ready" }>): string {
	return cardImage(talkKeyCard(view));
}

type TalkRelease = "latch" | "stop" | "none";

// Decides tap or hold. A press shorter than TAP_MS latches the talk (when latching is on) and the
// next press ends it. The clock is injected so tests do not wait.
export const TAP_MS = 300;

export class TalkGesture {
	private readonly now: () => number;
	private downAt: number | null = null;
	private endsLatch = false;

	constructor(now: () => number = Date.now) {
		this.now = now;
	}

	// latchedHere: a latched talk from this key is running. That press only ends it.
	down(latchedHere: boolean): "start" | "stop" {
		this.downAt = this.now();
		this.endsLatch = latchedHere;
		return latchedHere ? "stop" : "start";
	}

	up(latch: boolean): TalkRelease {
		const downAt = this.downAt;
		this.downAt = null;
		if (downAt === null || this.endsLatch) return "none";
		return latch && this.now() - downAt < TAP_MS ? "latch" : "stop";
	}
}

export function privacyKeyView(state: State | null): StateKeyView {
	if (!state) return { kind: "offline" };
	return { kind: "ready", title: "Privacy", state: state.privacy.enabled ? 1 : 0 };
}

export type NoiseKeyView =
	| { kind: "offline" }
	| { kind: "ready"; label: string; status: "off" | "loading" | "active" | "failed" };

// The key acts on the first noise suppression effect of the Mic chain, like the setNoiseSuppression command.
function micNoise(state: State): Effect | undefined {
	return state.channels.find((channel) => channel.kind === "mic")?.effects.find((effect) => effect.kind === "noiseSuppression");
}

export function noiseKeyView(state: State | null): NoiseKeyView {
	if (!state) return { kind: "offline" };
	const noise = micNoise(state);
	const engine = noise?.status?.state ?? "off";
	return { kind: "ready", label: "Noise", status: noise?.enabled ? (engine === "off" ? "loading" : engine) : "off" };
}

export function noiseKeyCard(view: Extract<NoiseKeyView, { kind: "ready" }>): KeyCard {
	const art = { path: ICON_PATHS.graphic_eq };
	switch (view.status) {
		case "off":
			return { tone: "normal", art, label: view.label };
		case "loading":
			return { tone: "accent", art, label: view.label, badge: "LOADING" };
		case "active":
			return { tone: "live", art, label: view.label, badge: "ON" };
		case "failed":
			return { tone: "alert", art, label: view.label, badge: "FAILED" };
	}
}

export function noiseKeyImage(view: Extract<NoiseKeyView, { kind: "ready" }>): string {
	return cardImage(noiseKeyCard(view));
}

export function noiseCommand(state: State | null): Command | null {
	if (!state) return null;
	return { type: "setNoiseSuppression", enabled: !micNoise(state)?.enabled };
}

export function privacyCommand(state: State | null): Command | null {
	if (!state) return null;
	return { type: "setPrivacy", enabled: !state.privacy.enabled };
}

export const VIRTUAL_CHAT_UID = `${brand.pluginUuid}.device.mic`;

// A value is a Discord device id or the uid of one of the app's own devices. "" leaves that device as it is.
export type DiscordDevicesSettings = {
	input?: string;
	output?: string;
};

const DISCORD_WAITING_LABEL: Record<Exclude<Discord["status"], "connected">, string> = {
	off: "Discord off",
	connecting: "Connecting",
	needsAuthorization: "Authorize",
	error: "Error",
};

function discordWaiting(discord: Discord): StateKeyView | null {
	if (discord.status === "connected") return null;
	const label = DISCORD_WAITING_LABEL[discord.status];
	return { kind: discord.status === "off" || discord.status === "connecting" ? "missing" : "warning", label };
}

// Discord lists devices by its own ids, so an own device is matched by name, like the core does.
export function resolveDiscordDevice(value: string, devices: readonly DiscordDevice[], own: readonly OwnDevice[]): string | null {
	const direct = devices.find((d) => d.id === value);
	if (direct) return direct.id;
	const name = own.find((d) => d.uid === value)?.name ?? value;
	const wanted = name.trim().toLowerCase();
	return (devices.find((d) => d.name === name) ?? devices.find((d) => d.name.toLowerCase() === wanted))?.id ?? null;
}

function chosenDiscordDevices(settings: DiscordDevicesSettings): { input: string; output: string } {
	return { input: settings.input ?? VIRTUAL_CHAT_UID, output: settings.output ?? "" };
}

export function discordDevicesKeyView(state: State | null, settings: DiscordDevicesSettings): StateKeyView {
	if (!state) return { kind: "offline" };
	const { discord } = state;
	const waiting = discordWaiting(discord);
	if (waiting) return waiting;
	const { input, output } = chosenDiscordDevices(settings);
	if (input === "" && output === "") return { kind: "missing", label: "Set devices" };
	const inputSet = input === "" || resolveDiscordDevice(input, discord.inputDevices, state.devices.own) === discord.inputId;
	const outputSet = output === "" || resolveDiscordDevice(output, discord.outputDevices, state.devices.own) === discord.outputId;
	return { kind: "ready", title: "Discord", state: inputSet && outputSet ? 1 : 0 };
}

export function discordDevicesCommand(state: State | null, settings: DiscordDevicesSettings): Command | null {
	if (!state || state.discord.status !== "connected") return null;
	const { input, output } = chosenDiscordDevices(settings);
	if (input === "" && output === "") return null;
	return { type: "setDiscordDevices", ...(input === "" ? {} : { input }), ...(output === "" ? {} : { output }) };
}

export function discordMuteKeyView(state: State | null): StateKeyView {
	if (!state) return { kind: "offline" };
	return discordWaiting(state.discord) ?? { kind: "ready", title: "Mute", state: state.discord.mute ? 1 : 0 };
}

export function discordMuteCommand(state: State | null): Command | null {
	if (!state || state.discord.status !== "connected") return null;
	return { type: "setDiscordMute", muted: !state.discord.mute };
}

export function discordDeafenKeyView(state: State | null): StateKeyView {
	if (!state) return { kind: "offline" };
	return discordWaiting(state.discord) ?? { kind: "ready", title: "Deafen", state: state.discord.deaf ? 1 : 0 };
}

export function discordDeafenCommand(state: State | null): Command | null {
	if (!state || state.discord.status !== "connected") return null;
	return { type: "setDiscordDeaf", deafened: !state.discord.deaf };
}

export function inspectorCommand(state: State | null, payload: unknown): Command | null {
	if (!state || typeof payload !== "object" || payload === null || !("event" in payload)) return null;
	if (payload.event === "setPushToTalk" && "enabled" in payload && typeof payload.enabled === "boolean") {
		const channel = "channel" in payload ? payload.channel : undefined;
		if (channel === undefined) return { type: "setPushToTalk", mix: "chat", enabled: payload.enabled };
		if (typeof channel === "string" && state.channels.some((c) => c.id === channel)) return { type: "setPushToTalk", mix: "chat", enabled: payload.enabled, channel };
		return null;
	}
	if (payload.event === "setPrivacyScene" && "sceneId" in payload) {
		const id = payload.sceneId;
		if (id === null) return { type: "setPrivacyScene", sceneId: null };
		if (typeof id === "string" && state.video.scenes.some((s) => s.id === id)) return { type: "setPrivacyScene", sceneId: id };
	}
	return null;
}
