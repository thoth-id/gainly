import assert from "node:assert/strict";
import { test } from "node:test";
import { clamp01, peakDbText, peakHold, peakText, peakTitle, rateLimit, smoothLevel, volumeToDb, type Clock } from "./levels.ts";

test("smoothLevel attacks instantly and releases gradually", () => {
  assert.equal(smoothLevel(0.2, 0.8, 33), 0.8);
  assert.ok(smoothLevel(0.8, 0.1, 100) < 0.8);
  assert.equal(smoothLevel(0.8, 0.79, 1000), 0.79);
});

test("volumeToDb follows the fader taper", () => {
  assert.equal(volumeToDb(0), -120);
  assert.equal(volumeToDb(0.5), -30);
  assert.equal(volumeToDb(1), 0);
  assert.equal(volumeToDb(3), 0);
});

test("clamp01", () => {
  assert.equal(clamp01(-1), 0);
  assert.equal(clamp01(2), 1);
  assert.equal(clamp01(0.4), 0.4);
});

function fakeClock(): Clock & { advance(ms: number): void } {
  let t = 1000;
  let timers: { at: number; fn: () => void; id: number }[] = [];
  let next = 1;
  return {
    now: () => t,
    setTimeout(fn, ms) {
      const id = next++;
      timers.push({ at: t + ms, fn, id });
      return id;
    },
    clearTimeout(h) {
      timers = timers.filter((x) => x.id !== h);
    },
    advance(ms) {
      t += ms;
      const due = timers.filter((x) => x.at <= t);
      timers = timers.filter((x) => x.at > t);
      due.forEach((x) => x.fn());
    },
  };
}

test("rateLimit sends first at once, then the latest per interval", () => {
  const clock = fakeClock();
  const sent: number[] = [];
  const rl = rateLimit<number>(33, (v) => sent.push(v), clock);
  rl.push(1);
  rl.push(2);
  rl.push(3);
  assert.deepEqual(sent, [1]);
  clock.advance(33);
  assert.deepEqual(sent, [1, 3]);
  rl.push(4);
  rl.flush();
  assert.deepEqual(sent, [1, 3, 4]);
  rl.push(5);
  rl.cancel();
  clock.advance(100);
  assert.deepEqual(sent, [1, 3, 4]);
});

test("peakHold rises at once, holds, then falls linearly", () => {
  assert.deepEqual(peakHold(0.4, 500, 0.9, 33), { peak: 0.9, heldMs: 0 });
  assert.deepEqual(peakHold(0.9, 0, 0.2, 500), { peak: 0.9, heldMs: 500 });
  const falling = peakHold(0.9, 900, 0.2, 300);
  assert.equal(falling.heldMs, 1200);
  assert.ok(Math.abs(falling.peak - 0.8) < 1e-9);
  assert.equal(peakHold(0.9, 2000, 0.85, 1000).peak, 0.85);
});

test("the peak readout is in dB on the meter scale", () => {
  assert.equal(peakText(1), "0.0 dB peak");
  assert.equal(peakText(0.5), "-30.0 dB peak");
  assert.equal(peakText(0), "Silent");
  assert.equal(peakDbText(0.5), "-30.0 dB");
  assert.equal(peakDbText(0), "Silent");
});

test("the meter hover text joins the title and the live peak", () => {
  assert.equal(peakTitle("Mic level", 0.5), "Mic level · Peak -30.0 dB");
  assert.equal(peakTitle(undefined, 1), "Peak 0.0 dB");
  assert.equal(peakTitle("Mic level", 0), "Mic level · Peak silent");
});
