import { action, SingletonAction, type KeyDownEvent, type WillAppearEvent, type WillDisappearEvent } from "@elgato/streamdeck";
import { brand } from "../generated/brand.ts";
import { core } from "../core.ts";
import { pauseMediaCommand, pauseMediaKeyView } from "../view.ts";
import { renderStateKey } from "./keys.ts";

@action({ UUID: `${brand.pluginUuid}.pause-media` })
export class PauseMediaAction extends SingletonAction {
	private drawn = new Map<string, string>();

	constructor() {
		super();
		core.on("state", () => void this.renderAll());
	}

	override async onWillAppear(_ev: WillAppearEvent): Promise<void> {
		this.drawn.clear();
		await this.renderAll();
	}

	override onWillDisappear(ev: WillDisappearEvent): void {
		this.drawn.delete(ev.action.id);
	}

	override onKeyDown(ev: KeyDownEvent): void {
		const command = pauseMediaCommand(core.state);
		if (!command) return;
		const sent = core.send(command, (error) => {
			if (error) void ev.action.showAlert();
		});
		if (!sent) void ev.action.showAlert();
	}

	private async renderAll(): Promise<void> {
		for (const a of this.actions) {
			if (!a.isKey()) continue;
			await renderStateKey(a, "pause-media", pauseMediaKeyView(core.state), this.drawn);
		}
	}
}
