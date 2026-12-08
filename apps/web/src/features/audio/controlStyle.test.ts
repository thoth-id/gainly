import assert from "node:assert/strict";
import { test } from "node:test";
import { nextControlStyle, parseControlStyle } from "./controlStyle.ts";

test("parseControlStyle defaults to faders", () => {
  assert.equal(parseControlStyle(null), "faders");
  assert.equal(parseControlStyle("junk"), "faders");
  assert.equal(parseControlStyle("knobs"), "knobs");
});

test("nextControlStyle toggles", () => {
  assert.equal(nextControlStyle("faders"), "knobs");
  assert.equal(nextControlStyle("knobs"), "faders");
});
