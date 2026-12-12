// Draws the key images in static/imgs. Run by hand with `node scripts/draw-keys.mjs`; the output is committed.
// The plugin PNGs use macOS sips, the only non-Node tool here.
import { execFileSync } from "node:child_process";
import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { ICON_PATHS } from "../../../packages/client/src/icons.ts";

const out = join(dirname(fileURLToPath(import.meta.url)), "..", "static", "imgs");
mkdirSync(out, { recursive: true });

const WHITE = "#ffffff";
const RED = "#ff5a5a";
const BLUE = "#2f9bff";
const GREEN = "#3ddc84";

const glyphs = {
	speaker: `<path d="M4 9v6h4l5 4V5L8 9z"/><path d="M16 9a4 4 0 010 6"/><path d="M18.5 6.5a8 8 0 010 11"/>`,
	faders: `<path d="M6 4v16M12 4v16M18 4v16"/><rect x="3.5" y="14" width="5" height="3" rx="1"/><rect x="9.5" y="7" width="5" height="3" rx="1"/><rect x="15.5" y="11" width="5" height="3" rx="1"/>`,
	dial: `<circle cx="12" cy="12" r="8"/><path d="M12 12l4-5"/>`,
	window: `<rect x="3" y="5" width="18" height="14" rx="2"/><path d="M3 9h18M10 17l5-5M11 12h4v4"/>`,
};
glyphs.scene = `<rect x="3" y="5" width="18" height="14" rx="2"/><path d="M3 10h18M8 5l-2 5M14 5l-2 5M20 5l-2 5"/>`;
glyphs.sound = `<path d="M2 13a2 2 0 0 0 2-2V7a2 2 0 0 1 4 0v13a2 2 0 0 0 4 0V4a2 2 0 0 1 4 0v13a2 2 0 0 0 4 0v-4a2 2 0 0 1 2-2"/>`;
glyphs.headphones = `<path d="M3 14h3a2 2 0 0 1 2 2v3a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-7a9 9 0 0 1 18 0v7a2 2 0 0 1-2 2h-1a2 2 0 0 1-2-2v-3a2 2 0 0 1 2-2h3"/>`;
glyphs.stop = `<rect x="6" y="6" width="12" height="12" rx="2"/>`;
glyphs.pause = `<rect x="6" y="5" width="4" height="14" rx="1"/><rect x="14" y="5" width="4" height="14" rx="1"/>`;
glyphs.play = `<path d="M7 4l13 8-13 8z"/>`;
glyphs.mic = `<path d="M12 19v3"/><path d="M19 10v2a7 7 0 0 1-14 0v-2"/><rect x="9" y="2" width="6" height="13" rx="3"/>`;
glyphs.eye = `<path d="M2.06 12.35a1 1 0 0 1 0-.7 10.75 10.75 0 0 1 19.88 0 1 1 0 0 1 0 .7 10.75 10.75 0 0 1-19.88 0"/><circle cx="12" cy="12" r="3"/>`;
glyphs.eyeOff = `<path d="M10.73 5.08A10.43 10.43 0 0 1 12 5c4.5 0 8.3 2.9 9.94 7a10.8 10.8 0 0 1-1.67 2.68"/><path d="M6.61 6.61A10.7 10.7 0 0 0 2.06 12c1.64 4.1 5.44 7 9.94 7a10.4 10.4 0 0 0 5.39-1.61"/><path d="M14.12 14.12a3 3 0 1 1-4.24-4.24"/><path d="M2 2l20 20"/>`;
glyphs.headset = `<path d="M3 14v-2a9 9 0 0 1 18 0v2"/><rect x="3" y="14" width="4" height="6" rx="1.5"/><rect x="17" y="14" width="4" height="6" rx="1.5"/><path d="M19 20a4 4 0 0 1-4 2h-2"/>`;
const slash = `<path d="M4 4l16 16"/>`;

function svg(size, body, color) {
	return `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="${color}" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">${body}</svg>\n`;
}

function write(name, content) {
	writeFileSync(join(out, name), content);
}

write("volume.svg", svg(20, glyphs.dial, WHITE));
write("mute.svg", svg(20, glyphs.speaker + slash, WHITE));
write("mix-mute.svg", svg(20, glyphs.faders + slash, WHITE));
write("open-ui.svg", svg(20, glyphs.window, WHITE));
write("listen.svg", svg(20, glyphs.headphones, WHITE));
write("scene.svg", svg(20, glyphs.scene, WHITE));
write("sound.svg", svg(20, glyphs.sound, WHITE));
write("stop-sounds.svg", svg(20, glyphs.stop, WHITE));
write("pause-media.svg", svg(20, glyphs.pause, WHITE));
write("talk.svg", svg(20, glyphs.mic, WHITE));
write("noise.svg", svg(20, glyphs.sound, WHITE));
write("privacy.svg", svg(20, glyphs.eyeOff, WHITE));
write("discord-devices.svg", svg(20, glyphs.headset, WHITE));
write("discord-mute.svg", svg(20, glyphs.mic + slash, WHITE));
write("discord-deafen.svg", svg(20, glyphs.headphones + slash, WHITE));
write("category.svg", svg(28, glyphs.faders, WHITE));

write("volume-dial.svg", svg(72, glyphs.dial + `<path d="M12 12l4-5"/>`, WHITE));

// Default key images: the same 144 px card the plugin draws at run time (see cardImage in src/view.ts).
const TONES = { normal: "#f2f2f2", alert: RED, live: GREEN, accent: "#4aa8ff" };
const FONT = "'IBM Plex Sans', Helvetica, Arial, sans-serif";

function card(name, icon, label, tone = "normal", badge = "") {
	const color = TONES[tone];
	const stroke = tone === "normal" ? `stroke="#3a3a3a" stroke-width="1"` : `stroke="${color}" stroke-width="3"`;
	const bottom = badge ? 90 : 84;
	const pill = badge
		? `<rect x="40" y="12" width="64" height="20" rx="10" fill="${color}"/><text x="72" y="27" font-family="${FONT}" font-size="13" font-weight="700" fill="#0b0b0b" text-anchor="middle">${badge}</text>`
		: "";
	write(
		`${name}.svg`,
		`<svg xmlns="http://www.w3.org/2000/svg" width="144" height="144" viewBox="0 0 144 144">` +
			`<defs><linearGradient id="c" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#1c1c1c"/><stop offset="1" stop-color="#0e0e0e"/></linearGradient></defs>` +
			`<rect width="144" height="144" fill="#000"/>` +
			`<rect x="4" y="4" width="136" height="136" rx="20" fill="url(#c)" ${stroke}/>` +
			`<path transform="translate(44 ${bottom}) scale(${56 / 960})" fill="${color}" d="${ICON_PATHS[icon]}"/>` +
			pill +
			`<text x="72" y="118" font-family="${FONT}" font-size="20" font-weight="600" fill="${tone === "normal" ? "#cfcfcf" : color}" text-anchor="middle">${label}</text>` +
			`</svg>\n`,
	);
}

card("mute-on", "mic", "Mic");
card("mute-muted", "mic_off", "Mic", "alert", "MUTED");
card("mix-mute-on", "volume_up", "Mix");
card("mix-mute-muted", "volume_off", "Mix", "alert", "MUTED");
card("listen-personal", "headphones", "Personal");
card("listen-other", "headphones", "Chat", "accent");
card("scene-inactive", "movie", "Scene");
card("scene-active", "movie", "Scene", "accent", "LIVE");
card("sound-key", "graphic_eq", "Sound");
card("stop-sounds-idle", "stop", "Stop all");
card("stop-sounds-active", "stop", "Stop all", "alert");
card("pause-media-idle", "pause", "Pause");
card("pause-media-paused", "play_arrow", "Resume", "accent");
card("talk-idle", "mic", "Talk");
card("talk-active", "mic", "Talk", "live", "ON AIR");
card("noise-off", "graphic_eq", "Noise");
card("noise-on", "graphic_eq", "Noise", "live", "ON");
card("privacy-off", "visibility", "Privacy");
card("privacy-on", "visibility_off", "Privacy", "alert", "ON");
card("discord-devices-idle", "headset_mic", "Discord");
card("discord-devices-set", "headset_mic", "Discord", "accent", "SET");
card("discord-mute-on", "mic", "Mute");
card("discord-mute-muted", "mic_off", "Mute", "alert", "MUTED");
card("discord-deafen-on", "headphones", "Deafen");
card("discord-deafen-deaf", "volume_off", "Deafen", "alert", "DEAF");
card("open-ui-key", "tune", "Open");

for (const [size, name] of [[256, "plugin.png"], [512, "plugin@2x.png"]]) {
	const tmp = join(out, "plugin.tmp.svg");
	writeFileSync(
		tmp,
		`<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 24 24"><rect width="24" height="24" rx="5" fill="#1d2430"/><g transform="translate(4 4) scale(0.667)" fill="none" stroke="#fff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">${glyphs.faders}</g></svg>`,
	);
	execFileSync("sips", ["-s", "format", "png", tmp, "--out", join(out, name)], { stdio: "ignore" });
	rmSync(tmp);
}
