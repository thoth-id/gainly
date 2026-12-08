import { action, SingletonAction, type DidReceiveSettingsEvent, type KeyDownEvent, type WillAppearEvent, type WillDisappearEvent } from "@elgato/streamdeck";
import { brand } from "../generated/brand.ts";
import { core } from "../core.ts";
import { soundCommand, soundKeyView, type SoundSettings } from "../view.ts";
import { renderSoundKey } from "./keys.ts";

@action({ UUID: `${brand.pluginUuid}.sound` })
export class SoundAction extends SingletonAction<SoundSettings> {
	private settings = new Map<string, SoundSettings>();
	private drawn = new Map<string, string>();

	constructor() {
		super();
		core.on("state", () => void this.renderAll());
	}

	override async onWillAppear(ev: WillAppearEvent<SoundSettings>): Promise<void> {
		this.settings.set(ev.action.id, ev.payload.settings);
		this.drawn.delete(ev.action.id);
		await this.renderAll();
	}

	override onWillDisappear(ev: WillDisappearEvent<SoundSettings>): void {
		this.settings.delete(ev.action.id);
		this.drawn.delete(ev.action.id);
	}

	override async onDidReceiveSettings(ev: DidReceiveSettingsEvent<SoundSettings>): Promise<void> {
		this.settings.set(ev.action.id, ev.payload.settings);
		await this.renderAll();
	}

	override onKeyDown(ev: KeyDownEvent<SoundSettings>): void {
		const command = soundCommand(core.state, this.settings.get(ev.action.id) ?? ev.payload.settings);
		if (!command) return;
		const sent = core.send(command, (error) => {
			if (error) void ev.action.showAlert();
		});
		if (!sent) void ev.action.showAlert();
	}

	private async renderAll(): Promise<void> {
		for (const a of this.actions) {
			if (!a.isKey()) continue;
			await renderSoundKey(a, soundKeyView(core.state, this.settings.get(a.id) ?? {}), this.drawn);
		}
	}
}
