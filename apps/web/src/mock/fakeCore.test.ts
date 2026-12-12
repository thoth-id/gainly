import assert from "node:assert/strict";
import { test } from "node:test";
import type { Command } from "@app/client";
import { SAMPLE_COMMANDS } from "./sampleCommands.ts";
import { applyCommand, initialState } from "./testCore.ts";

test("the fake core starts with every part of the state", () => {
  const keys = ["revision", "product", "engine", "devices", "selection", "mic", "channels", "mixes", "overrides", "runningApps", "dialMix", "listen", "hardwareVolume", "hardwareTarget", "video", "talk", "privacy", "noiseSuppression", "sounds", "playing", "mediaPause", "nowPlaying", "discord"];
  assert.deepEqual(Object.keys(initialState()).sort(), keys.sort());
});

test("a command no feature handles fails", () => {
  const outcome = applyCommand(initialState(), { type: "nope" } as unknown as Command);
  assert.deepEqual(outcome, { ok: false, error: "unhandled command: nope" });
});

test("a feature handles every kind of command", () => {
  for (const command of Object.values(SAMPLE_COMMANDS)) {
    const outcome = applyCommand(initialState(), command);
    assert.ok(outcome.ok || outcome.error !== `unhandled command: ${command.type}`, command.type);
  }
});
