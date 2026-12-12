import { cpSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { brand } from "../src/generated/brand.ts";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const sdPlugin = join(root, `${brand.pluginUuid}.sdPlugin`);
const id = (name) => `${brand.pluginUuid}.${name}`;

const keyStates = (base, names = ["Unmuted", "Muted"], suffixes = ["on", "muted"]) =>
	names.map((Name, i) => ({ Image: `imgs/${base}-${suffixes[i]}`, Name, ShowTitle: false }));

const manifest = {
	$schema: "https://schemas.elgato.com/streamdeck/plugins/manifest.json",
	UUID: brand.pluginUuid,
	Name: brand.pluginName,
	Version: "0.9.0.0",
	Author: brand.pluginName,
	Description: `Control the ${brand.pluginName} audio mixer from Stream Deck.`,
	Category: brand.category,
	CategoryIcon: "imgs/category",
	Icon: "imgs/plugin",
	CodePath: "bin/plugin.js",
	SDKVersion: 3,
	Nodejs: { Version: "24" },
	Software: { MinimumVersion: "7.1" },
	OS: [{ Platform: "mac", MinimumVersion: "13" }],
	PropertyInspectorPath: "ui/inspector.html",
	Actions: [
		{
			Name: "Channel Volume",
			UUID: id("volume"),
			Icon: "imgs/volume",
			Tooltip: "Dial for a channel volume in the selected dial mix.",
			Controllers: ["Encoder"],
			Encoder: {
				layout: "layouts/volume.json",
				Icon: "imgs/volume-dial",
				TriggerDescription: {
					Rotate: "Adjust volume",
					Push: "Mute or unmute",
					Touch: "Next dial mix",
				},
			},
			States: [{ Image: "imgs/volume-dial" }],
		},
		{
			Name: "Channel Mute",
			UUID: id("mute"),
			Icon: "imgs/mute",
			Tooltip: "Mutes or unmutes a channel in a mix.",
			Controllers: ["Keypad"],
			DisableAutomaticStates: true,
			States: keyStates("mute"),
		},
		{
			Name: "Mix Mute",
			UUID: id("mix-mute"),
			Icon: "imgs/mix-mute",
			Tooltip: "Mutes or unmutes a whole mix.",
			Controllers: ["Keypad"],
			DisableAutomaticStates: true,
			States: keyStates("mix-mute"),
		},
		{
			Name: "Listen To",
			UUID: id("listen"),
			Icon: "imgs/listen",
			Tooltip: "Chooses what your headphones play: Personal, Chat, Stream or nothing. Highlighted while they play something other than Personal.",
			Controllers: ["Keypad"],
			DisableAutomaticStates: true,
			States: keyStates("listen", ["Personal", "Other"], ["personal", "other"]),
		},
		{
			Name: "Scene",
			UUID: id("scene"),
			Icon: "imgs/scene",
			Tooltip: "Switches the video scene. Highlighted while it is the active one.",
			Controllers: ["Keypad"],
			DisableAutomaticStates: true,
			States: keyStates("scene", ["Inactive", "Active"], ["inactive", "active"]),
		},
		{
			Name: "Play Sound",
			UUID: id("sound"),
			Icon: "imgs/sound",
			Tooltip: "Plays a soundboard sound. The key shows its emoji and a badge while it plays.",
			Controllers: ["Keypad"],
			DisableAutomaticStates: true,
			States: [
				{ Image: "imgs/sound-key", Name: "Idle", ShowTitle: false },
				{ Image: "imgs/sound-key", Name: "Playing", ShowTitle: false },
			],
		},
		{
			Name: "Stop All Sounds",
			UUID: id("stop-sounds"),
			Icon: "imgs/stop-sounds",
			Tooltip: "Stops every soundboard sound. Red while a sound is playing.",
			Controllers: ["Keypad"],
			DisableAutomaticStates: true,
			States: keyStates("stop-sounds", ["Idle", "Playing"], ["idle", "active"]),
		},
		{
			Name: "Pause Media",
			UUID: id("pause-media"),
			Icon: "imgs/pause-media",
			Tooltip: "Pauses what plays in music apps and browsers; press again to resume only what it paused. Highlighted while paused.",
			Controllers: ["Keypad"],
			DisableAutomaticStates: true,
			States: keyStates("pause-media", ["Idle", "Paused"], ["idle", "paused"]),
		},
		{
			Name: "Talk",
			UUID: id("talk"),
			Icon: "imgs/talk",
			Tooltip: "Push-to-talk, talk to one mix only, or cough. Hold to talk, tap to latch. Green while the talk runs.",
			Controllers: ["Keypad"],
			DisableAutomaticStates: true,
			States: keyStates("talk", ["Idle", "On air"], ["idle", "active"]),
		},
		{
			Name: "Noise Suppression",
			UUID: id("noise"),
			Icon: "imgs/noise",
			Tooltip: "Turns noise suppression on the mic on or off. Green while it cleans the mic, blue while it loads, red if it failed.",
			Controllers: ["Keypad"],
			DisableAutomaticStates: true,
			States: keyStates("noise", ["Off", "On"], ["off", "on"]),
		},
		{
			Name: "Privacy",
			UUID: id("privacy"),
			Icon: "imgs/privacy",
			Tooltip: "Cuts to the privacy scene and mutes the mic in every mix. Press again to restore.",
			Controllers: ["Keypad"],
			DisableAutomaticStates: true,
			States: keyStates("privacy", ["Off", "On"], ["off", "on"]),
		},
		{
			Name: "Discord Devices",
			UUID: id("discord-devices"),
			Icon: "imgs/discord-devices",
			Tooltip: "Sets Discord's input and output devices. Highlighted while Discord already uses them.",
			Controllers: ["Keypad"],
			DisableAutomaticStates: true,
			States: keyStates("discord-devices", ["Idle", "Set"], ["idle", "set"]),
		},
		{
			Name: "Discord Mute",
			UUID: id("discord-mute"),
			Icon: "imgs/discord-mute",
			Tooltip: "Mutes or unmutes your microphone in Discord. Red while muted.",
			Controllers: ["Keypad"],
			DisableAutomaticStates: true,
			States: keyStates("discord-mute"),
		},
		{
			Name: "Discord Deafen",
			UUID: id("discord-deafen"),
			Icon: "imgs/discord-deafen",
			Tooltip: "Deafens or undeafens you in Discord. Red while deafened.",
			Controllers: ["Keypad"],
			DisableAutomaticStates: true,
			States: keyStates("discord-deafen", ["Hearing", "Deafened"], ["on", "deaf"]),
		},
		{
			Name: `Open ${brand.pluginName}`,
			UUID: id("open-ui"),
			Icon: "imgs/open-ui",
			Tooltip: `Opens the ${brand.pluginName} web interface.`,
			Controllers: ["Keypad"],
			SupportedInMultiActions: false,
			States: [{ Image: "imgs/open-ui-key", ShowTitle: false }],
		},
	],
};

rmSync(join(sdPlugin, "ui"), { recursive: true, force: true });
rmSync(join(sdPlugin, "imgs"), { recursive: true, force: true });
rmSync(join(sdPlugin, "layouts"), { recursive: true, force: true });
mkdirSync(sdPlugin, { recursive: true });
cpSync(join(root, "static"), sdPlugin, { recursive: true });
const inspector = join(sdPlugin, "ui", "inspector.html");
writeFileSync(inspector, readFileSync(inspector, "utf8").replaceAll("%PRODUCT_NAME%", brand.pluginName));
writeFileSync(join(sdPlugin, "manifest.json"), `${JSON.stringify(manifest, null, "\t")}\n`);
