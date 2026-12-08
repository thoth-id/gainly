import assert from "node:assert/strict";
import { test } from "node:test";
import { MIX_META, destinationText } from "./mixMeta.ts";
import type { Mix, MixId } from "@app/client";

const mix = (id: MixId, destination: string): Mix => ({
  id,
  name: id,
  volume: 1,
  muted: false,
  destination,
  appearance: { icon: null, color: null },
  hidden: false,
});

test("destinationText prefers the core's device name", () => {
  assert.equal(destinationText(mix("personal", "Headphones")), "Headphones");
  assert.equal(destinationText(mix("chat", "Virtual Chat")), "Virtual Chat");
});

test("destinationText falls back to labels", () => {
  assert.equal(destinationText(mix("personal", "")), "No output");
  assert.equal(destinationText(mix("chat", "")), "Virtual Chat");
  assert.equal(destinationText(mix("stream", "")), "Virtual Stream");
});

test("mix labels are Personal, Chat and Stream", () => {
  assert.deepEqual([MIX_META.personal.label, MIX_META.chat.label, MIX_META.stream.label], ["Personal", "Chat", "Stream"]);
});
