import { action, SingletonAction, type DialDownEvent, type DialRotateEvent, type DialAction, type DidReceiveSettingsEvent, type TouchTapEvent, type WillAppearEvent, type WillDisappearEvent } from "@elgato/streamdeck";
import { brand } from "../generated/brand.ts";
import { core } from "../core.ts";
import { throttle } from "../throttle.ts";
import { dialCard, dialDelta, dialGauge, dialIcon, dialView, findChannel, nextMix, type ChannelSettings } from "../view.ts";

const FEEDBACK_INTERVAL_MS = 66;

interface Dial {
	action: DialAction<ChannelSettings>;
	settings: ChannelSettings;
	draw: ReturnType<typeof throttle>;
	icon: string;
	card: string;
}

@action({ UUID: `${brand.pluginUuid}.volume` })
export class VolumeAction extends SingletonAction<ChannelSettings> {
	private dials = new Map<string, Dial>();

	constructor() {
		super();
		const redraw = (): void => this.dials.forEach((d) => d.draw.run());
		core.on("state", redraw);
		core.on("meters", redraw);
	}

	override async onWillAppear(ev: WillAppearEvent<ChannelSettings>): Promise<void> {
		if (!ev.action.isDial()) return;
		const dial: Dial = {
			action: ev.action,
			settings: ev.payload.settings,
			draw: throttle(() => void this.render(dial), FEEDBACK_INTERVAL_MS),
			icon: "",
			card: "",
		};
		this.dials.set(ev.action.id, dial);
		await this.render(dial);
	}

	override onWillDisappear(ev: WillDisappearEvent<ChannelSettings>): void {
		this.dials.get(ev.action.id)?.draw.cancel();
		this.dials.delete(ev.action.id);
	}

	override onDidReceiveSettings(ev: DidReceiveSettingsEvent<ChannelSettings>): void {
		const dial = this.dials.get(ev.action.id);
		if (!dial) return;
		dial.settings = ev.payload.settings;
		dial.draw.run();
	}

	override onDialRotate(ev: DialRotateEvent<ChannelSettings>): void {
		const channel = this.target(ev.action.id);
		if (!channel || !core.state) return;
		const delta = dialDelta(ev.payload.ticks);
		if (delta === 0) return;
		this.send(ev.action, { type: "adjustVolume", channel: channel.id, mix: core.state.dialMix, delta });
	}

	override onDialDown(ev: DialDownEvent<ChannelSettings>): void {
		const channel = this.target(ev.action.id);
		const state = core.state;
		if (!channel || !state) return;
		const muted = !channel.sends[state.dialMix].muted;
		this.send(ev.action, { type: "setMute", channel: channel.id, mix: state.dialMix, muted });
	}

	override onTouchTap(ev: TouchTapEvent<ChannelSettings>): void {
		if (!core.state) return;
		this.send(ev.action, { type: "setDialMix", mix: nextMix(core.state.dialMix, core.state.mixes) });
	}

	private target(id: string): ReturnType<typeof findChannel> {
		const dial = this.dials.get(id);
		return core.state && dial ? findChannel(core.state, dial.settings.channel) : undefined;
	}

	private send(source: DialAction<ChannelSettings>, command: Parameters<typeof core.send>[0]): void {
		const sent = core.send(command, (error) => {
			if (error) void source.showAlert();
		});
		if (!sent) void source.showAlert();
	}

	private async render(dial: Dial): Promise<void> {
		const view = dialView(core.state, core.meters, dial.settings);
		const ready = view.kind === "ready";
		const icon = ready ? dialIcon(view) : "";
		const card = dialCard(ready && view.muted);
		const changed = { ...(icon !== dial.icon ? { icon } : {}), ...(card !== dial.card ? { card } : {}) };
		dial.icon = icon;
		dial.card = card;
		if (ready) {
			await dial.action.setFeedback({
				...changed,
				title: view.title,
				mix: view.mixName,
				value: `${view.percent}`,
				unit: "%",
				gauge: dialGauge(view.percent, view.meter, view.muted),
			});
			return;
		}
		await dial.action.setFeedback({
			...changed,
			title: view.kind === "offline" ? "Offline" : "Set channel",
			mix: "",
			value: "",
			unit: "",
			gauge: dialGauge(0, 0, true),
		});
	}
}
