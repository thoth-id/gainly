import assert from "node:assert/strict";
import { test } from "node:test";
import { engineBadge, engineFacts } from "./engineLogic.ts";

test("the engine badge says running or stopped", () => {
  assert.deepEqual(engineBadge({ running: true }), { label: "Running", tone: "neutral" });
  assert.deepEqual(engineBadge({ running: false }), { label: "Stopped", tone: "danger" });
});

test("engine facts show the rate in kHz, the xruns and the driver", () => {
  assert.deepEqual(engineFacts({ sampleRate: 48000, xruns: 0, driverInstalled: true }), ["48 kHz · 0 xruns", "Driver installed"]);
  assert.deepEqual(engineFacts({ sampleRate: 44100, xruns: 1, driverInstalled: false }), ["44.1 kHz · 1 xrun", "Driver not installed"]);
});
