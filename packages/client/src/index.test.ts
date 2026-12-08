import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { test } from "node:test";
import { MIX_IDS, PROTOCOL_VERSION } from "./index.ts";

test("the index exports every generated type", () => {
  const index = readFileSync(new URL("./index.ts", import.meta.url), "utf8");
  const generated = readdirSync(new URL("./generated/", import.meta.url)).filter((file) => file.endsWith(".ts"));
  assert.ok(generated.length > 0);
  for (const file of generated) assert.ok(index.includes(`"./generated/${file}"`), file);
});

test("the mixes are listed in display order", () => {
  assert.deepEqual(MIX_IDS, ["personal", "chat", "stream"]);
  assert.equal(PROTOCOL_VERSION, 1);
});
