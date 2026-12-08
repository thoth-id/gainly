import assert from "node:assert/strict";
import { test } from "node:test";
import type { Sound } from "@app/client";
import {
  EMOJI_CHOICES,
  MAX_SOUND_BYTES,
  categoriesOf,
  emojiProblem,
  SOUND_LIMITS,
  gridMove,
  groupSounds,
  moveTarget,
  soundContentType,
  soundFileProblem,
  soundLabel,
} from "./soundLogic.ts";

function sound(id: string, category: string | null = null): Sound {
  return { id, name: id, emoji: null, category, volume: 1, mode: "play", durationMs: 1000, file: `${id}.wav` };
}

test("categories keep their first-seen order and sounds without one go last", () => {
  const groups = groupSounds([sound("a"), sound("b", "Memes"), sound("c", "Alerts"), sound("d", "Memes")]);
  assert.deepEqual(
    groups.map((g) => [g.title, g.sounds.map((s) => s.id)]),
    [["Memes", ["b", "d"]], ["Alerts", ["c"]], ["No category", ["a"]]],
  );
  assert.deepEqual(groupSounds([]), []);
  assert.deepEqual(categoriesOf([sound("a"), sound("b", "X"), sound("c", "X")]), ["X"]);
});

test("moving swaps with the neighbor in the same category", () => {
  const list = [sound("a", "X"), sound("b", "Y"), sound("c", "X"), sound("d", "Y")];
  assert.equal(moveTarget(list, "c", -1), 0);
  assert.equal(moveTarget(list, "a", 1), 2);
  assert.equal(moveTarget(list, "a", -1), null);
  assert.equal(moveTarget(list, "d", 1), null);
  assert.equal(moveTarget(list, "zz", 1), null);
});

test("the content type comes from the extension first, then the declared type", () => {
  assert.equal(soundContentType({ name: "Horn.WAV", type: "" }), "audio/wav");
  assert.equal(soundContentType({ name: "a.caf", type: "" }), "audio/x-caf");
  assert.equal(soundContentType({ name: "a.m4a", type: "audio/x-m4a" }), "audio/mp4");
  assert.equal(soundContentType({ name: "noext", type: "audio/mpeg; codecs=x" }), "audio/mpeg");
  assert.equal(soundContentType({ name: "a.ogg", type: "audio/ogg" }), null);
  assert.equal(soundContentType({ name: "a.png", type: "image/png" }), null);
});

test("files are checked for format, size and emptiness", () => {
  assert.equal(soundFileProblem({ name: "a.mp3", type: "audio/mpeg", size: 1000 }), null);
  assert.match(soundFileProblem({ name: "a.ogg", type: "audio/ogg", size: 1000 }) ?? "", /use wav/);
  assert.match(soundFileProblem({ name: "a.wav", type: "", size: MAX_SOUND_BYTES + 1 }) ?? "", /20 MB/);
  assert.match(soundFileProblem({ name: "a.wav", type: "", size: 0 }) ?? "", /empty/);
});

test("labels come from file names", () => {
  assert.equal(soundLabel("Air  horn.final.wav"), "Air horn.final");
  assert.equal(soundLabel(".wav"), "Sound");
  assert.equal(soundLabel("x".repeat(100) + ".mp3").length, 64);
});

test("the emoji field takes one emoji and nothing else", () => {
  for (const ok of ["", "  ", "😀", "❤️", "👍🏽", "👨‍👩‍👧", "🇧🇷", "1️⃣"]) assert.equal(emojiProblem(ok), null, ok);
  for (const bad of ["a", "ab", "1", "😀😀", "x😀", "hi 😀"]) assert.equal(emojiProblem(bad), "Use a single emoji", bad);
});

test("the built-in emoji grid has forty distinct single emojis", () => {
  assert.equal(EMOJI_CHOICES.length, 40);
  assert.equal(new Set(EMOJI_CHOICES).size, 40);
  for (const e of EMOJI_CHOICES) assert.equal(emojiProblem(e), null, e);
});

test("arrow keys move through a wrapping grid", () => {
  const tile = (col: number, row: number): { left: number; top: number; width: number; height: number } => ({ left: col * 100, top: row * 100, width: 90, height: 90 });
  const rects = [tile(0, 0), tile(1, 0), tile(2, 0), tile(0, 1), tile(1, 1)];
  assert.equal(gridMove(rects, 1, "ArrowRight"), 2);
  assert.equal(gridMove(rects, 2, "ArrowRight"), 3, "wraps to the next row in reading order");
  assert.equal(gridMove(rects, 4, "ArrowRight"), null);
  assert.equal(gridMove(rects, 0, "ArrowLeft"), null);
  assert.equal(gridMove(rects, 1, "ArrowDown"), 4);
  assert.equal(gridMove(rects, 2, "ArrowDown"), 4, "nearest tile in the row below");
  assert.equal(gridMove(rects, 4, "ArrowUp"), 1);
  assert.equal(gridMove(rects, 0, "ArrowUp"), null);
  assert.equal(gridMove(rects, 4, "ArrowDown"), null);
  assert.equal(gridMove(rects, 3, "Home"), 0);
  assert.equal(gridMove(rects, 0, "Home"), null);
  assert.equal(gridMove(rects, 1, "End"), 4);
});

test("the limits text uses the enforced limits", () => {
  assert.equal(SOUND_LIMITS, "Up to 20 MB and 60 s.");
});
