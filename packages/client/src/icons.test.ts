import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { test } from "node:test";
import { GLYPHS, GLYPH_ICON, ICON_LABELS, ICON_ORDER, ICON_PATHS, ICON_VIEWBOX } from "./index.ts";

test("generated icons are up to date with Material Symbols", () => {
  execFileSync("node", [new URL("../../../scripts/icons.mjs", import.meta.url).pathname, "--check"], { stdio: "pipe" });
});

test("every icon id has artwork, and a label", () => {
  assert.equal(ICON_ORDER.length, 29);
  for (const id of ICON_ORDER) {
    assert.ok(GLYPHS[id].length > 0, id);
    assert.ok(ICON_LABELS[id], id);
  }
  assert.ok(GLYPHS.app.length > 0);
});

test("each icon id draws its mapped Material Symbols name", () => {
  for (const id of [...ICON_ORDER, "app"] as const) assert.equal(GLYPHS[id], ICON_PATHS[GLYPH_ICON[id]], id);
});

test("every path is filled artwork in the shared viewBox", () => {
  assert.equal(ICON_VIEWBOX, "0 -960 960 960");
  for (const [name, d] of Object.entries(ICON_PATHS)) assert.match(d, /^[Mm][\d. -]+/, name);
});
