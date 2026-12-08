import assert from "node:assert/strict";
import { test } from "node:test";
import {
  batteryName,
  absentNote,
  batteryParts,
  bluetoothModel,
  detailSections,
  framesMs,
  summaryParts,
  summaryText,
  transportBadge,
  transportLabel,
} from "./deviceInfoLogic.ts";
import type { BluetoothInfo, Device, DeviceInfo, DeviceSide } from "@app/client";
import { PRODUCT_NAME } from "../../generated/brand.ts";

const dev = (uid: string, over: Partial<Device> = {}): Device => ({ uid, name: uid, transport: "usb", isVirtual: false, present: true, ...over });

const side = (over: Partial<DeviceSide> = {}): DeviceSide => ({ channels: 2, latencyMs: 12.5, volumeControl: true, muteControl: false, dataSource: null, ...over });

const info = (over: Partial<DeviceInfo> = {}): DeviceInfo => ({
  manufacturer: null,
  modelUid: null,
  sampleRate: 48000,
  sampleRates: [44100, 48000],
  bufferFrames: 512,
  clockDomain: 0,
  input: null,
  output: null,
  creator: null,
  bluetooth: null,
  ...over,
});

const airpods = (over: Partial<BluetoothInfo> = {}): BluetoothInfo => ({
  address: "0A:1B:2C:3D:4E:51",
  productId: "0x2014",
  vendorId: "0x004C",
  model: "AirPods Pro (2nd generation)",
  firmware: "9B47",
  kind: "Headphones",
  connected: true,
  battery: { left: 77, right: 75, case: 100, single: null },
  ...over,
});

const line = (device: Device, i: DeviceInfo | undefined, role: "mic" | "personalOutput", own = false): string =>
  summaryText(summaryParts({ device, info: i, role, own, product: PRODUCT_NAME }));

test("framesMs converts frames at a sample rate", () => {
  assert.equal(framesMs(480, 48000), 10);
  assert.equal(framesMs(480, null), null);
});

test("a USB mic shows transport, rate and input channels", () => {
  const mic = info({ input: side({ channels: 2 }) });
  assert.equal(line(dev("wave"), mic, "mic"), "USB · 48 kHz · 2 in");
});

test("an output shows its output channels", () => {
  const speakers = info({ output: side({ channels: 2 }) });
  assert.equal(line(dev("s", { transport: "builtin" }), speakers, "personalOutput"), "Built-in · 48 kHz · 2 out");
});

test("AirPods show the model and every battery", () => {
  const pods = info({ bluetooth: airpods() });
  assert.equal(line(dev("x", { transport: "bluetooth" }), pods, "personalOutput"), "AirPods Pro (2nd generation) · L 77% R 75% Case 100%");
});

test("a Bluetooth device with one battery shows its percent", () => {
  const speaker = info({ bluetooth: airpods({ model: null, vendorId: "0x000A", productId: "0xFFFF", kind: "Speaker", battery: { left: null, right: null, case: null, single: 64 } }) });
  assert.equal(line(dev("x", { transport: "bluetooth" }), speaker, "personalOutput"), "Bluetooth speaker · 64%");
});

test("an unknown Apple product is named by its id, never guessed", () => {
  const unknown = airpods({ model: null, productId: "0x2030" });
  assert.equal(bluetoothModel(unknown), "Apple product 0x2030");
  assert.equal(bluetoothModel(airpods({ model: null, vendorId: "0x046D" })), null);
  assert.equal(bluetoothModel(airpods({ model: null, productId: null })), null);
});

test("a Bluetooth device that is not connected has no battery and falls back to the rate", () => {
  const away = info({ bluetooth: airpods({ connected: false, battery: { left: null, right: null, case: null, single: null } }) });
  assert.equal(line(dev("x", { transport: "bluetooth", present: false }), away, "personalOutput"), "AirPods Pro (2nd generation) · 48 kHz");
});

test("a virtual device names the app that created it", () => {
  const wave = info({ creator: { driverBundleId: "com.elgato.WaveLink3VirtualAudio", driverName: "WaveLink3VirtualAudio", appBundleId: "com.elgato.WaveLink3", appName: "Elgato Wave Link" } });
  const parts = summaryParts({ device: dev("w", { transport: "virtual", isVirtual: true }), info: wave, role: "mic", own: false, product: PRODUCT_NAME });
  assert.equal(summaryText(parts), "Created by Elgato Wave Link");
  assert.deepEqual(parts[0], { kind: "creator", text: "Created by Elgato Wave Link", appBundleId: "com.elgato.WaveLink3" });
});

test("a creator without an app falls back to the plug-in name", () => {
  const plugin = info({ creator: { driverBundleId: "audio.existential.BlackHole2ch", driverName: null, appBundleId: null, appName: null } });
  assert.equal(line(dev("b", { transport: "virtual" }), plugin, "mic"), "Created by audio.existential.BlackHole2ch");
});

test("the app's own devices say they were created by the product", () => {
  assert.equal(line(dev("o", { transport: "virtual" }), undefined, "mic", true), `Created by ${PRODUCT_NAME}`);
});

test("a virtual device with no known creator shows its transport", () => {
  assert.equal(line(dev("v", { transport: "virtual" }), info({ input: side({ channels: 2 }) }), "mic"), "Virtual · 48 kHz · 2 in");
});

test("no info and no known transport gives an empty line", () => {
  assert.equal(line(dev("u", { transport: "other" }), undefined, "mic"), "");
  assert.equal(line(dev("u", { transport: "usb" }), undefined, "mic"), "USB");
});

test("batteryParts keeps the order and flags a low level at 20 percent and under", () => {
  const parts = batteryParts({ left: 20, right: 21, case: null, single: null });
  assert.deepEqual(parts, [
    { label: "L", percent: 20, low: true },
    { label: "R", percent: 21, low: false },
  ]);
  assert.deepEqual(batteryParts({ left: null, right: null, case: null, single: null }), []);
});

test("detail sections follow the device's kind", () => {
  const pods = info({ manufacturer: "Apple Inc.", modelUid: "2014 4c", output: side({ channels: 2, dataSource: "Headphones" }), bluetooth: airpods({ battery: { left: 15, right: 75, case: 100, single: null } }) });
  const sections = detailSections({ device: dev("0A-1B-2C-3D-4E-51:output", { name: "AirPods", transport: "bluetooth" }), info: pods, role: "personalOutput", own: false, product: PRODUCT_NAME, dev: false });
  assert.deepEqual(sections.map((s) => s.id), ["general", "audio", "bluetooth"]);
  const general = sections[0]!.rows;
  assert.deepEqual(general.find((r) => r.label === "Model"), { label: "Model", value: "AirPods Pro (2nd generation)" });
  assert.equal(general.find((r) => r.label === "Status")?.value, "Connected");
  const audio = sections[1]!.rows;
  assert.deepEqual(audio.find((r) => r.label === "Channels"), { label: "Channels", value: "2 out" });
  assert.equal(audio.find((r) => r.label === "Buffer")?.value, "512 frames, 10.7 ms");
  assert.equal(audio.find((r) => r.label === "Volume control")?.value, "Yes");
  assert.equal(audio.find((r) => r.label === "Mute control")?.value, "No");
  assert.equal(audio.find((r) => r.label === "Data source")?.value, "Headphones");
  const battery = sections[2]!.rows.filter((r) => r.label.startsWith("Battery"));
  assert.deepEqual(battery.map((r) => [r.label, r.value, r.warn]), [["Battery left", "15%", true], ["Battery right", "75%", false], ["Battery case", "100%", false]]);
});

test("dev mode adds the raw ids with copy buttons", () => {
  const wave = info({ modelUid: "Elgato Wave Link Chat MixIN", creator: { driverBundleId: "com.elgato.WaveLink3VirtualAudio", driverName: "WaveLink3VirtualAudio", appBundleId: "com.elgato.WaveLink3", appName: "Elgato Wave Link" }, clockDomain: 7 });
  const input = { device: dev("3A4B", { transport: "virtual", isVirtual: true }), info: wave, role: "mic", own: false, product: PRODUCT_NAME } as const;
  assert.equal(detailSections({ ...input, dev: false }).some((s) => s.id === "ids"), false);
  const ids = detailSections({ ...input, dev: true }).find((s) => s.id === "ids");
  assert.deepEqual(ids?.rows.map((r) => r.label), ["UID", "Model UID", "Clock domain", "Plug-in ID", "App ID"]);
  assert.ok(ids?.rows.every((r) => r.copy === true));
  const virtual = detailSections({ ...input, dev: false }).find((s) => s.id === "virtual");
  assert.deepEqual(virtual?.rows[0], { label: "Created by", value: "Elgato Wave Link", appBundleId: "com.elgato.WaveLink3" });
});

test("a device that is gone still lists its last known details and says so", () => {
  const gone = dev("m", { present: false });
  assert.equal(absentNote(gone, info()), "Not connected. These are the last known details.");
  assert.equal(absentNote(gone, undefined), "Not connected. No other details are known.");
  assert.equal(absentNote(dev("m"), info()), null);
  const sections = detailSections({ device: gone, info: undefined, role: "mic", own: false, product: PRODUCT_NAME, dev: false });
  assert.deepEqual(sections.map((s) => s.id), ["general"]);
  assert.equal(sections[0]!.rows.find((r) => r.label === "Status")?.value, "Not found");
});

test("the app's own devices get a virtual section naming the product", () => {
  const sections = detailSections({ device: dev("o", { name: "Virtual Chat", transport: "virtual", isVirtual: true }), info: undefined, role: "mic", own: true, product: PRODUCT_NAME, dev: false });
  assert.deepEqual(sections.map((s) => s.id), ["general", "virtual"]);
  assert.equal(sections[1]!.rows[0]!.value, PRODUCT_NAME);
});

test("every transport the core names has a label and a badge, and other has neither", () => {
  const names = ["builtin", "usb", "bluetooth", "hdmi", "displayport", "airplay", "virtual", "aggregate", "continuity", "thunderbolt", "pci", "firewire", "avb"];
  for (const name of names) {
    assert.notEqual(transportLabel(name), "", name);
    assert.equal(transportBadge(name), name);
  }
  assert.equal(transportLabel("displayport"), "DisplayPort");
  assert.equal(transportLabel("continuity"), "iPhone (Continuity)");
  assert.equal(transportBadge("built-in"), "builtin");
  for (const name of ["other", "", "constructor"]) assert.equal(transportBadge(name), null, name);
  assert.equal(transportLabel("other"), "");
});

test("batteryName spells out the side, and falls back for a single battery", () => {
  assert.equal(batteryName({ label: "L", percent: 50, low: false }), "Left");
  assert.equal(batteryName({ label: "Case", percent: 50, low: false }), "Case");
  assert.equal(batteryName({ label: "", percent: 50, low: false }), "Battery");
});
