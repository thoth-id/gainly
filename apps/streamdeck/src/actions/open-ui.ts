import streamDeck, { action, SingletonAction, type WillAppearEvent } from "@elgato/streamdeck";
import { brand } from "../generated/brand.ts";
import { API_ORIGIN, core } from "../core.ts";
import { openUiImage, statusImage } from "../view.ts";

@action({ UUID: `${brand.pluginUuid}.open-ui` })
export class OpenUiAction extends SingletonAction {
	private drawn = new Map<string, boolean>();

	constructor() {
		super();
		core.on("state", () => void this.renderAll());
	}

	override async onWillAppear(ev: WillAppearEvent): Promise<void> {
		this.drawn.delete(ev.action.id);
		await this.renderAll();
	}

	override async onKeyDown(): Promise<void> {
		if (!core.connected) return;
		await streamDeck.system.openUrl(`${API_ORIGIN}/`);
	}

	private async renderAll(): Promise<void> {
		const online = core.connected;
		for (const a of this.actions) {
			if (!a.isKey() || this.drawn.get(a.id) === online) continue;
			this.drawn.set(a.id, online);
			await a.setImage(online ? openUiImage() : statusImage("offline"));
			await a.setTitle("");
		}
	}
}
