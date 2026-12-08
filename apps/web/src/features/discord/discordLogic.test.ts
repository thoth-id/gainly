import assert from "node:assert/strict";
import { test } from "node:test";
import type { Discord, OwnDevice } from "@app/client";
import { MIC_UID, OUTPUT_UID, STREAM_UID } from "../../generated/brand.ts";
import { canConnect, canSaveApp, connectLabel, statusNote, usesVirtualChat, virtualChat } from "./discordLogic.ts";

const base: Discord = { status: "off", message: null, configured: false, inputId: null, outputId: null, inputDevices: [], outputDevices: [], mute: false, deaf: false };
const own: OwnDevice[] = [
  { uid: STREAM_UID, name: "Virtual Stream", direction: "input", present: true },
  { uid: MIC_UID, name: "Virtual Chat", direction: "input", present: true },
  { uid: OUTPUT_UID, name: "Virtual Output", direction: "output", present: true },
];

test("saving needs both the client ID and the secret", () => {
  assert.equal(canSaveApp("123", "secret"), true);
  assert.equal(canSaveApp("123", ""), false);
  assert.equal(canSaveApp("  ", "secret"), false);
});

test("connect shows once the app is stored and until Discord is connected", () => {
  assert.equal(canConnect(base), false);
  assert.equal(canConnect({ ...base, configured: true, status: "needsAuthorization" }), true);
  assert.equal(canConnect({ ...base, configured: true, status: "error" }), true);
  assert.equal(canConnect({ ...base, configured: true, status: "connected" }), false);
  assert.equal(connectLabel("needsAuthorization"), "Authorize in Discord");
  assert.equal(connectLabel("error"), "Connect to Discord");
});

test("the core's message wins over the default note", () => {
  assert.equal(statusNote({ ...base, status: "error", message: "invalid_client" }), "invalid_client");
  assert.equal(statusNote({ ...base, status: "connected" }), null);
  assert.equal(statusNote({ ...base, status: "off", configured: true }), null);
  assert.match(statusNote(base) ?? "", /Add your Discord application/);
  assert.match(statusNote({ ...base, status: "connecting" }) ?? "", /Open Discord/);
});

test("Virtual Chat is the own input whose uid ends in .device.mic", () => {
  assert.equal(virtualChat(own)?.name, "Virtual Chat");
  assert.equal(virtualChat([]), null);
  assert.equal(virtualChat(own.filter((d) => d.direction === "output")), null);
});

test("Discord uses Virtual Chat when its input is the device of that name", () => {
  const devices = [
    { id: "a", name: "Default" },
    { id: "b", name: "virtual chat" },
  ];
  const connected: Discord = { ...base, status: "connected", inputDevices: devices };
  assert.equal(usesVirtualChat({ ...connected, inputId: "b" }, own), true);
  assert.equal(usesVirtualChat({ ...connected, inputId: "a" }, own), false);
  assert.equal(usesVirtualChat({ ...connected, inputId: null }, own), false);
  assert.equal(usesVirtualChat({ ...connected, inputId: "b" }, []), false);
});
