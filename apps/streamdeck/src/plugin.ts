import streamDeck from "@elgato/streamdeck";
import { core } from "./core.ts";
import { VIRTUAL_CHAT_UID, inspectorCommand } from "./view.ts";
import { DiscordDeafenAction } from "./actions/discord-deafen.ts";
import { DiscordDevicesAction } from "./actions/discord-devices.ts";
import { DiscordMuteAction } from "./actions/discord-mute.ts";
import { ListenAction } from "./actions/listen.ts";
import { MixMuteAction } from "./actions/mix-mute.ts";
import { MuteAction } from "./actions/mute.ts";
import { NoiseAction } from "./actions/noise.ts";
import { OpenUiAction } from "./actions/open-ui.ts";
import { PauseMediaAction } from "./actions/pause-media.ts";
import { SceneAction } from "./actions/scene.ts";
import { SoundAction } from "./actions/sound.ts";
import { PrivacyAction } from "./actions/privacy.ts";
import { StopSoundsAction } from "./actions/stop-sounds.ts";
import { TalkAction } from "./actions/talk.ts";
import { VolumeAction } from "./actions/volume.ts";

streamDeck.actions.registerAction(new VolumeAction());
streamDeck.actions.registerAction(new MuteAction());
streamDeck.actions.registerAction(new MixMuteAction());
streamDeck.actions.registerAction(new ListenAction());
streamDeck.actions.registerAction(new SceneAction());
streamDeck.actions.registerAction(new SoundAction());
streamDeck.actions.registerAction(new StopSoundsAction());
streamDeck.actions.registerAction(new PauseMediaAction());
streamDeck.actions.registerAction(new TalkAction());
streamDeck.actions.registerAction(new NoiseAction());
streamDeck.actions.registerAction(new PrivacyAction());
streamDeck.actions.registerAction(new DiscordDevicesAction());
streamDeck.actions.registerAction(new DiscordMuteAction());
streamDeck.actions.registerAction(new DiscordDeafenAction());
streamDeck.actions.registerAction(new OpenUiAction());

function sendOptions(): void {
	const state = core.state;
	void streamDeck.ui.sendToPropertyInspector({
		connected: state !== null,
		channels: (state?.channels ?? []).map((c) => ({ id: c.id, name: c.name, kind: c.kind })),
		mixes: (state?.mixes ?? []).map((m) => ({ id: m.id, name: m.name, hidden: m.hidden })),
		scenes: (state?.video.scenes ?? []).map((s) => ({ id: s.id, name: s.name })),
		pushToTalkChat: Object.fromEntries((state?.channels ?? []).map((c) => [c.id, c.sends.chat.pushToTalk])),
		privacyScene: state?.privacy.sceneId ?? null,
		discord: {
			inputs: state?.discord.inputDevices ?? [],
			outputs: state?.discord.outputDevices ?? [],
			ownInputs: (state?.devices.own ?? []).filter((d) => d.direction === "input").map((d) => ({ id: d.uid, name: d.name })),
			ownOutputs: (state?.devices.own ?? []).filter((d) => d.direction === "output").map((d) => ({ id: d.uid, name: d.name })),
			defaultInput: VIRTUAL_CHAT_UID,
		},
		sounds: (state?.sounds ?? []).map((s) => ({ id: s.id, name: s.emoji ? `${s.emoji} ${s.name}` : s.name, category: s.category })),
	});
}

streamDeck.ui.onDidAppear(sendOptions);
streamDeck.ui.onSendToPlugin((ev) => {
	const command = inspectorCommand(core.state, ev.payload);
	if (command) core.send(command);
	sendOptions();
});
core.on("state", () => {
	if (streamDeck.ui.action) sendOptions();
});

streamDeck.connect();
core.start();
