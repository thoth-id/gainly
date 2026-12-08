import { action, SingletonAction, type DidReceiveSettingsEvent, type KeyDownEvent, type WillAppearEvent, type WillDisappearEvent } from "@elgato/streamdeck";
import { brand } from "../generated/brand.ts";
import { blink } from "../blink.ts";
import { core } from "../core.ts";
import { findChannel, muteKeyView, type ChannelSettings } from "../view.ts";
import { renderKey } from "./keys.ts";

@action({ UUID: `${brand.pluginUuid}.mute` })
export class MuteAction extends SingletonAction<ChannelSettings> {
	private settings = new Map<string, ChannelSettings>();
	private drawn = new Map<string, string>();

	constructor() {
		super();
		core.on("state", () => void this.renderAll());
		blink.subscribe(() => void this.renderAll());
	}

	override async onWillAppear(ev: WillAppearEvent<ChannelSettings>): Promise<void> {
		this.settings.set(ev.action.id, ev.payload.settings);
		this.drawn.delete(ev.action.id);
		await this.renderAll();
	}

	override onWillDisappear(ev: WillDisappearEvent<ChannelSettings>): void {
		this.settings.delete(ev.action.id);
		this.drawn.delete(ev.action.id);
	}

	override async onDidReceiveSettings(ev: DidReceiveSettingsEvent<ChannelSettings>): Promise<void> {
		this.settings.set(ev.action.id, ev.payload.settings);
		await this.renderAll();
	}

	override onKeyDown(ev: KeyDownEvent<ChannelSettings>): void {
		const state = core.state;
		const settings = this.settings.get(ev.action.id) ?? ev.payload.settings;
		const channel = state ? findChannel(state, settings.channel) : undefined;
		if (!channel) return;
		const mix = settings.mix ?? "personal";
		const sent = core.send({ type: "setMute", channel: channel.id, mix, muted: !channel.sends[mix].muted }, (error) => {
			if (error) void ev.action.showAlert();
		});
		if (!sent) void ev.action.showAlert();
	}

	private async renderAll(): Promise<void> {
		for (const a of this.actions) {
			if (!a.isKey()) continue;
			await renderKey(a, muteKeyView(core.state, this.settings.get(a.id) ?? {}, blink.phase), this.drawn);
		}
	}
}
