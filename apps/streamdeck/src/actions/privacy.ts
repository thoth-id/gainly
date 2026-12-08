import { action, SingletonAction, type KeyDownEvent, type WillAppearEvent, type WillDisappearEvent } from "@elgato/streamdeck";
import { brand } from "../generated/brand.ts";
import { core } from "../core.ts";
import { privacyCommand, privacyKeyView } from "../view.ts";
import { renderStateKey } from "./keys.ts";

@action({ UUID: `${brand.pluginUuid}.privacy` })
export class PrivacyAction extends SingletonAction {
	private drawn = new Map<string, string>();

	constructor() {
		super();
		core.on("state", () => void this.renderAll());
	}

	override async onWillAppear(ev: WillAppearEvent): Promise<void> {
		this.drawn.delete(ev.action.id);
		await this.renderAll();
	}

	override onWillDisappear(ev: WillDisappearEvent): void {
		this.drawn.delete(ev.action.id);
	}

	override onKeyDown(ev: KeyDownEvent): void {
		const command = privacyCommand(core.state);
		if (!command) return;
		const sent = core.send(command, (error) => {
			if (error) void ev.action.showAlert();
		});
		if (!sent) void ev.action.showAlert();
	}

	private async renderAll(): Promise<void> {
		for (const a of this.actions) {
			if (!a.isKey()) continue;
			await renderStateKey(a, "privacy", privacyKeyView(core.state), this.drawn);
		}
	}
}
