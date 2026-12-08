import assert from "node:assert/strict";
import test from "node:test";
import { formatBytes, formatClock, formatDb, formatDuration, formatKilohertz, formatMs, plural } from "./format.ts";

test("plural picks one or many", () => {
  assert.equal(plural(1, "sound"), "1 sound");
  assert.equal(plural(0, "sound"), "0 sounds");
  assert.equal(plural(2, "mix", "mixes"), "2 mixes");
});

test("formatClock writes minutes, and hours from an hour up", () => {
  assert.equal(formatClock(0), "0:00");
  assert.equal(formatClock(59.9), "0:59");
  assert.equal(formatClock(187), "3:07");
  assert.equal(formatClock(3723), "1:02:03");
  assert.equal(formatClock(-4), "0:00");
  assert.equal(formatClock(Number.NaN), "0:00");
});

test("formatDuration shows tenths under ten seconds", () => {
  assert.equal(formatDuration(2876), "2.9 s");
  assert.equal(formatDuration(12_400), "12 s");
  assert.equal(formatDuration(65_000), "1:05");
});

test("formatBytes picks a unit", () => {
  assert.equal(formatBytes(512), "512 B");
  assert.equal(formatBytes(2048), "2 KB");
  assert.equal(formatBytes(5.5 * 1024 * 1024), "5.5 MB");
});

test("formatKilohertz and formatMs drop useless decimals", () => {
  assert.equal(formatKilohertz(48000), "48 kHz");
  assert.equal(formatKilohertz(44100), "44.1 kHz");
  assert.equal(formatMs(20), "20 ms");
  assert.equal(formatMs(10.666), "10.7 ms");
});

test("formatDb keeps one decimal", () => {
  assert.equal(formatDb(-18.44), "-18.4 dB");
  assert.equal(formatDb(0), "0.0 dB");
});
