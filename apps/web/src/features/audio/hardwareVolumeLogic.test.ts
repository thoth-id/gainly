import assert from "node:assert/strict";
import { test } from "node:test";
import { HARDWARE_VOLUME_OPTIONS, hardwareVolumeAnnouncement, hardwareVolumeCaption, hardwareVolumeLabel, hardwareVolumeTitle } from "./hardwareVolumeLogic.ts";
import type { Channel } from "@app/client";

const browser = { id: "app-1", name: "Browser" } as Channel;

test("the options are the two modes, headphones first", () => {
  assert.deepEqual(HARDWARE_VOLUME_OPTIONS, ["headphones", "playingApp"]);
  for (const mode of HARDWARE_VOLUME_OPTIONS) {
    assert.notEqual(hardwareVolumeLabel(mode), "");
    assert.notEqual(hardwareVolumeTitle(mode), "");
    assert.notEqual(hardwareVolumeAnnouncement(mode), "");
  }
});

test("the caption names the target only in the Playing app mode", () => {
  const channels = [browser];
  assert.equal(hardwareVolumeCaption({ hardwareVolume: "headphones", hardwareTarget: "app-1", channels }), "Keys act on your headphones now.");
  assert.equal(hardwareVolumeCaption({ hardwareVolume: "playingApp", hardwareTarget: "app-1", channels }), "Keys act on Browser now.");
  assert.equal(hardwareVolumeCaption({ hardwareVolume: "playingApp", hardwareTarget: null, channels }), "Keys act on your headphones now.");
  assert.equal(hardwareVolumeCaption({ hardwareVolume: "playingApp", hardwareTarget: "gone", channels }), "Keys act on your headphones now.");
});
