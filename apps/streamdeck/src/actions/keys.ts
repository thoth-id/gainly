import { keyImage, noiseKeyImage, soundKeyImage, stateKeyImage, statusImage, talkKeyImage, type KeyView, type NoiseKeyView, type SoundKeyView, type StateKeyKind, type StateKeyView, type StatusTone, type TalkKeyView } from "../view.ts";

interface KeyTarget {
	id: string;
	setState(state: 0 | 1): Promise<void>;
	setImage(image?: string): Promise<void>;
	setTitle(title?: string): Promise<void>;
}

// Draws a key from its view. Skips the calls when nothing changed since the last draw.
export async function renderKey(action: KeyTarget, view: KeyView, last: Map<string, string>): Promise<void> {
	const signature = JSON.stringify(view);
	if (last.get(action.id) === signature) return;
	last.set(action.id, signature);

	if (view.kind === "ready") {
		await action.setState(view.muted ? 1 : 0);
		await action.setImage(keyImage(view));
		await action.setTitle("");
		return;
	}
	await action.setImage(statusImage(view.kind === "offline" ? "offline" : view.label));
	await action.setTitle("");
}

const TONES: Record<"offline" | "missing" | "alert" | "warning", StatusTone> = {
	offline: "idle",
	missing: "idle",
	alert: "alert",
	warning: "warning",
};

// Same as renderKey for two-state keys, where state 1 is the highlighted one.
export async function renderStateKey(action: KeyTarget, kind: StateKeyKind, view: StateKeyView, last: Map<string, string>): Promise<void> {
	const signature = JSON.stringify(view);
	if (last.get(action.id) === signature) return;
	last.set(action.id, signature);

	if (view.kind === "ready") {
		await action.setState(view.state);
		await action.setImage(stateKeyImage(kind, view));
		await action.setTitle("");
		return;
	}
	await action.setImage(statusImage(view.kind === "offline" ? "offline" : view.label, TONES[view.kind]));
	await action.setTitle("");
}

export async function renderSoundKey(action: KeyTarget, view: SoundKeyView, last: Map<string, string>): Promise<void> {
	const signature = JSON.stringify(view);
	if (last.get(action.id) === signature) return;
	last.set(action.id, signature);

	if (view.kind === "ready") {
		await action.setState(view.playing ? 1 : 0);
		await action.setImage(soundKeyImage(view));
		await action.setTitle("");
		return;
	}
	await action.setImage(statusImage(view.kind === "offline" ? "offline" : view.label, view.kind === "alert" ? "alert" : "idle"));
	await action.setTitle("");
}

export async function renderTalkKey(action: KeyTarget, view: TalkKeyView, last: Map<string, string>): Promise<void> {
	const signature = JSON.stringify(view);
	if (last.get(action.id) === signature) return;
	last.set(action.id, signature);

	if (view.kind === "ready") {
		await action.setState(view.status === "onAir" ? 1 : 0);
		await action.setImage(talkKeyImage(view));
		await action.setTitle("");
		return;
	}
	await action.setImage(statusImage(view.kind === "offline" ? "offline" : view.label));
	await action.setTitle("");
}

export async function renderNoiseKey(action: KeyTarget, view: NoiseKeyView, last: Map<string, string>): Promise<void> {
	const signature = JSON.stringify(view);
	if (last.get(action.id) === signature) return;
	last.set(action.id, signature);

	if (view.kind === "ready") {
		await action.setState(view.status === "off" ? 0 : 1);
		await action.setImage(noiseKeyImage(view));
		await action.setTitle("");
		return;
	}
	await action.setImage(statusImage("offline"));
	await action.setTitle("");
}
