import { action, SingletonAction, type DidReceiveSettingsEvent, type KeyDownEvent, type WillAppearEvent, type WillDisappearEvent } from "@elgato/streamdeck";
import { brand } from "../generated/brand.ts";
import { core } from "../core.ts";
import { sceneCommand, sceneKeyView, type SceneSettings } from "../view.ts";
import { renderStateKey } from "./keys.ts";

@action({ UUID: `${brand.pluginUuid}.scene` })
export class SceneAction extends SingletonAction<SceneSettings> {
	private settings = new Map<string, SceneSettings>();
	private drawn = new Map<string, string>();

	constructor() {
		super();
		core.on("state", () => void this.renderAll());
	}

	override async onWillAppear(ev: WillAppearEvent<SceneSettings>): Promise<void> {
		this.settings.set(ev.action.id, ev.payload.settings);
		this.drawn.delete(ev.action.id);
		await this.renderAll();
	}

	override onWillDisappear(ev: WillDisappearEvent<SceneSettings>): void {
		this.settings.delete(ev.action.id);
		this.drawn.delete(ev.action.id);
	}

	override async onDidReceiveSettings(ev: DidReceiveSettingsEvent<SceneSettings>): Promise<void> {
		this.settings.set(ev.action.id, ev.payload.settings);
		await this.renderAll();
	}

	override onKeyDown(ev: KeyDownEvent<SceneSettings>): void {
		const command = sceneCommand(core.state, this.settings.get(ev.action.id) ?? ev.payload.settings);
		if (!command) return;
		const sent = core.send(command, (error) => {
			if (error) void ev.action.showAlert();
		});
		if (!sent) void ev.action.showAlert();
	}

	private async renderAll(): Promise<void> {
		for (const a of this.actions) {
			if (!a.isKey()) continue;
			await renderStateKey(a, "scene", sceneKeyView(core.state, this.settings.get(a.id) ?? {}), this.drawn);
		}
	}
}
