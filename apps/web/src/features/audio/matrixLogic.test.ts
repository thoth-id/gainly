import assert from "node:assert/strict";
import { test } from "node:test";
import { appsRow, channelSubtitle, hiddenMixesLabel } from "./matrixLogic.ts";
import type { AppItem } from "./routing.ts";

const app = (name: string): AppItem => ({ bundleId: name, name, iconVersion: null, running: true, channelId: null, active: false });

test("the hidden mixes label counts", () => {
  assert.equal(hiddenMixesLabel(0), "Hidden mixes");
  assert.equal(hiddenMixesLabel(1), "1 hidden mix");
  assert.equal(hiddenMixesLabel(2), "2 hidden mixes");
});

test("the apps row says No apps, the subtitle, or how many icons are left out", () => {
  assert.deepEqual(appsRow([], "Spotify"), { shown: [], caption: "No apps" });
  assert.equal(appsRow([app("a"), app("b")], "Everything else").caption, "Everything else");
  const many = ["a", "b", "c", "d", "e", "f"].map(app);
  const row = appsRow(many, "Everything else");
  assert.equal(row.shown.length, 3);
  assert.equal(row.caption, "+3");
});

test("a channel's subtitle says what feeds it", () => {
  assert.equal(channelSubtitle("mic", { micDevice: "Elgato Wave:3", sounds: 0 }), "Elgato Wave:3");
  assert.equal(channelSubtitle("mic", { micDevice: null, sounds: 0 }), "No input");
  assert.equal(channelSubtitle("soundboard", { micDevice: null, sounds: 12 }), "12 sounds");
  assert.equal(channelSubtitle("soundboard", { micDevice: null, sounds: 1 }), "1 sound");
  assert.equal(channelSubtitle("app", { micDevice: null, sounds: 0 }), "");
});
