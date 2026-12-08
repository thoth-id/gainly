import { action, SingletonAction, type DidReceiveSettingsEvent, type KeyDownEvent, type WillAppearEvent, type WillDisappearEvent } from "@elgato/streamdeck";
import { brand } from "../generated/brand.ts";
import { core } from "../core.ts";
import { discordDevicesCommand, discordDevicesKeyView, type DiscordDevicesSettings } from "../view.ts";
import { renderStateKey } from "./keys.ts";

@action({ UUID: `${brand.pluginUuid}.discord-devices` })
export class DiscordDevicesAction extends SingletonAction<DiscordDevicesSettings> {
	private settings = new Map<string, DiscordDevicesSettings>();
	private drawn = new Map<string, string>();

	constructor() {
		super();
		core.on("state", () => void this.renderAll());
	}

	override async onWillAppear(ev: WillAppearEvent<DiscordDevicesSettings>): Promise<void> {
		this.settings.set(ev.action.id, ev.payload.settings);
		this.drawn.delete(ev.action.id);
		await this.renderAll();
	}

	override onWillDisappear(ev: WillDisappearEvent<DiscordDevicesSettings>): void {
		this.settings.delete(ev.action.id);
		this.drawn.delete(ev.action.id);
	}

	override async onDidReceiveSettings(ev: DidReceiveSettingsEvent<DiscordDevicesSettings>): Promise<void> {
		this.settings.set(ev.action.id, ev.payload.settings);
		await this.renderAll();
	}

	override onKeyDown(ev: KeyDownEvent<DiscordDevicesSettings>): void {
		const command = discordDevicesCommand(core.state, this.settings.get(ev.action.id) ?? ev.payload.settings);
		if (!command) return;
		const sent = core.send(command, (error) => {
			if (error) void ev.action.showAlert();
		});
		if (!sent) void ev.action.showAlert();
	}

	private async renderAll(): Promise<void> {
		for (const a of this.actions) {
			if (!a.isKey()) continue;
			await renderStateKey(a, "discord-devices", discordDevicesKeyView(core.state, this.settings.get(a.id) ?? {}), this.drawn);
		}
	}
}
