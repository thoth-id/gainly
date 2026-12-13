import { action, SingletonAction, type DidReceiveSettingsEvent, type KeyDownEvent, type KeyUpEvent, type WillAppearEvent, type WillDisappearEvent } from "@elgato/streamdeck";
import { blink } from "../blink.ts";
import { brand } from "../generated/brand.ts";
import { core } from "../core.ts";
import type { TalkSpec } from "@app/client";
import { talkCommand, talkIsLatchedHere, talkKeyView, talkLatchEnabled, talkSpec, TalkGesture, type TalkSettings } from "../view.ts";
import { renderTalkKey } from "./keys.ts";

@action({ UUID: `${brand.pluginUuid}.talk` })
export class TalkAction extends SingletonAction<TalkSettings> {
	private settings = new Map<string, TalkSettings>();
	private drawn = new Map<string, string>();
	private gestures = new Map<string, TalkGesture>();
	// The spec each key last sent: its push-to-talk mixes are computed at press and can change while the talk runs.
	private pressed = new Map<string, TalkSpec>();

	constructor() {
		super();
		core.on("state", () => void this.renderAll());
		blink.subscribe(() => void this.renderAll());
	}

	override async onWillAppear(ev: WillAppearEvent<TalkSettings>): Promise<void> {
		this.settings.set(ev.action.id, ev.payload.settings);
		this.drawn.delete(ev.action.id);
		await this.renderAll();
	}

	override onWillDisappear(ev: WillDisappearEvent<TalkSettings>): void {
		this.settings.delete(ev.action.id);
		this.drawn.delete(ev.action.id);
		this.gestures.delete(ev.action.id);
		this.pressed.delete(ev.action.id);
	}

	override async onDidReceiveSettings(ev: DidReceiveSettingsEvent<TalkSettings>): Promise<void> {
		this.settings.set(ev.action.id, ev.payload.settings);
		await this.renderAll();
	}

	override onKeyDown(ev: KeyDownEvent<TalkSettings>): void {
		const settings = this.settings.get(ev.action.id) ?? ev.payload.settings;
		const decision = this.gesture(ev.action.id).down(talkIsLatchedHere(core.state, settings, this.pressed.get(ev.action.id)));
		const spec = talkSpec(core.state, settings);
		if (decision !== "stop") this.pressed.set(ev.action.id, spec);
		const sent = core.send(decision === "stop" ? { type: "stopTalk" } : talkCommand(settings, spec, false), (error) => {
			if (error) void ev.action.showAlert();
		});
		if (!sent) void ev.action.showAlert();
	}

	override onKeyUp(ev: KeyUpEvent<TalkSettings>): void {
		const settings = this.settings.get(ev.action.id) ?? ev.payload.settings;
		const release = this.gesture(ev.action.id).up(talkLatchEnabled(settings));
		const spec = this.pressed.get(ev.action.id);
		if (release === "latch" && spec) core.send(talkCommand(settings, spec, true));
		else if (release === "stop") core.send({ type: "stopTalk" });
	}

	private gesture(id: string): TalkGesture {
		let gesture = this.gestures.get(id);
		if (!gesture) {
			gesture = new TalkGesture();
			this.gestures.set(id, gesture);
		}
		return gesture;
	}

	private async renderAll(): Promise<void> {
		for (const a of this.actions) {
			if (!a.isKey()) continue;
			await renderTalkKey(a, talkKeyView(core.state, this.settings.get(a.id) ?? {}, blink.phase, this.pressed.get(a.id)), this.drawn);
		}
	}
}
