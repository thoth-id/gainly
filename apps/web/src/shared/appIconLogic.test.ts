import assert from "node:assert/strict";
import { test } from "node:test";
import { clearMissing, iconUrls, isMissing, markMissing } from "./appIconLogic.ts";

test("icon urls carry both sizes and the version", () => {
  assert.deepEqual(iconUrls({ bundleId: "com.apple.Safari", version: null }), {
    src: "/icons/com.apple.Safari.png?size=32",
    srcSet: "/icons/com.apple.Safari.png?size=64 2x",
  });
  assert.deepEqual(iconUrls({ bundleId: "a.b", version: "1 2-3.4" }), {
    src: "/icons/a.b.png?size=32&v=1%202-3.4",
    srcSet: "/icons/a.b.png?size=64&v=1%202-3.4 2x",
  });
});

test("missing icons are remembered by bundle id", () => {
  clearMissing();
  assert.equal(isMissing("a.b"), false);
  markMissing("a.b");
  assert.equal(isMissing("a.b"), true);
  assert.equal(isMissing("a.c"), false);
  clearMissing();
});
