import assert from "node:assert/strict";
import { test } from "node:test";
import { absentNote, canConnect, canForget, connectLabel, ownDevicesFor, deviceGlyph, deviceIcon, displayName, findDevice, isSelected, manualMicNote, rankText, stepIndex } from "./devicesLogic.ts";
import type { BluetoothInfo, Device, DeviceInfo, OwnDevice } from "@app/client";

const dev = (uid: string, over: Partial<Device> = {}): Device => ({ uid, name: uid, transport: "usb", isVirtual: false, present: true, ...over });

test("displayName never shows a raw uid", () => {
  assert.equal(displayName(dev("AirPods", { name: "AirPods Pro" })), "AirPods Pro");
  assert.equal(displayName(dev("38-04:output")), "Unknown device");
  assert.equal(displayName(dev("x", { name: " " })), "Unknown device");
});

test("rankText is a padded 1-based rank", () => {
  assert.equal(rankText(0), "01");
  assert.equal(rankText(11), "12");
});

test("stepIndex stops at both ends", () => {
  assert.equal(stepIndex(3, 0, -1), null);
  assert.equal(stepIndex(3, 0, 1), 1);
  assert.equal(stepIndex(3, 2, 1), null);
  assert.equal(stepIndex(3, 2, -1), 1);
  assert.equal(stepIndex(1, 0, 1), null);
});

test("canForget only for devices that are not connected", () => {
  assert.equal(canForget(dev("a")), false);
  assert.equal(canForget(dev("a", { present: false })), true);
});

test("isSelected and findDevice match by uid", () => {
  const a = dev("a");
  assert.equal(isSelected(a, "a"), true);
  assert.equal(isSelected(a, null), false);
  assert.equal(findDevice([a], "a"), a);
  assert.equal(findDevice([a], "b"), null);
  assert.equal(findDevice([a], null), null);
});

test("deviceGlyph picks the icon from role, transport and name", () => {
  assert.equal(deviceGlyph(dev("m"), "mic"), "mic");
  assert.equal(deviceGlyph(dev("o", { transport: "bluetooth" }), "personalOutput"), "headphones");
  assert.equal(deviceGlyph(dev("o", { name: "Studio Headphones" }), "personalOutput"), "headphones");
  assert.equal(deviceGlyph(dev("o", { transport: "built-in", name: "Speakers" }), "personalOutput"), "speaker");
  assert.equal(deviceGlyph(null, "personalOutput"), "speaker");
});

test("deviceIcon prefers the icon the user chose, by uid", () => {
  const speaker = dev("o", { name: "Speakers" });
  assert.equal(deviceIcon(speaker, "personalOutput", {}), "speaker");
  assert.equal(deviceIcon(speaker, "personalOutput", { o: "car" }), "car");
  assert.equal(deviceIcon(speaker, "personalOutput", { other: "car" }), "speaker");
  assert.equal(deviceIcon(null, "mic", { o: "car" }), "mic");
});

test("ownDevicesFor puts inputs with the mic role and outputs with the personal output role", () => {
  const own: OwnDevice[] = [
    { uid: "chat", name: "Virtual Chat", direction: "input", present: true },
    { uid: "stream", name: "Virtual Stream", direction: "input", present: true },
    { uid: "out", name: "Virtual Output", direction: "output", present: false },
  ];
  assert.deepEqual(ownDevicesFor(own, "mic").map((d) => d.uid), ["chat", "stream"]);
  assert.deepEqual(ownDevicesFor(own, "personalOutput").map((d) => d.uid), ["out"]);
  assert.deepEqual(ownDevicesFor([], "mic"), []);
});

const paired: BluetoothInfo = { address: "0A:1B:2C:3D:4E:53", productId: null, vendorId: null, model: null, firmware: null, kind: "Headphones", connected: false, battery: { left: null, right: null, case: null, single: null } };
const info = (bluetooth: BluetoothInfo | null): DeviceInfo => ({ manufacturer: null, modelUid: null, sampleRate: null, sampleRates: [], bufferFrames: null, clockDomain: 0, input: null, output: null, creator: null, bluetooth });

test("canConnect only for paired Bluetooth devices that are not connected", () => {
  assert.equal(canConnect(dev("a", { present: false }), info(paired)), true);
  assert.equal(canConnect(dev("a", { present: true }), info(paired)), false);
  assert.equal(canConnect(dev("a", { present: false }), info(null)), false);
  assert.equal(canConnect(dev("a", { present: false }), undefined), false);
});

test("absentNote tells a paired device from one that is gone", () => {
  assert.equal(absentNote(info(paired)), "not connected");
  assert.equal(absentNote(info(null)), "not found");
  assert.equal(absentNote(undefined), "not found");
});

test("manualMicNote only hints at a connected Bluetooth mic that is not in use", () => {
  const pods = dev("p", { transport: "bluetooth" });
  assert.match(manualMicNote(pods, "mic", false) ?? "", /Use as/);
  assert.equal(manualMicNote(pods, "mic", true), undefined);
  assert.equal(manualMicNote(pods, "personalOutput", false), undefined);
  assert.equal(manualMicNote(dev("u"), "mic", false), undefined);
  assert.equal(manualMicNote(dev("p", { transport: "bluetooth", present: false }), "mic", false), undefined);
});

test("connectLabel follows the attempt", () => {
  assert.equal(connectLabel("idle"), "Connect");
  assert.equal(connectLabel("connecting"), "Connecting...");
  assert.equal(connectLabel("failed"), "Retry");
});
