import assert from "node:assert/strict";
import { test } from "node:test";
import { matrixColumns, matrixFits } from "./layout.ts";

test("matrixFits needs room for the channel column and every mix", () => {
  assert.equal(matrixFits(1144, 3, 0, 16), true);
  assert.equal(matrixFits(900, 3, 0, 16), false);
  assert.equal(matrixFits(920, 2, 1, 16), true);
  assert.equal(matrixFits(390, 1, 0, 16), false);
});

test("a hidden mix needs less room than a visible one", () => {
  assert.equal(matrixFits(800, 2, 1, 16), false);
  assert.equal(matrixFits(830, 1, 2, 16), true);
  assert.equal(matrixFits(850, 2, 1, 16), false);
});

test("matrixFits grows with the font size", () => {
  assert.equal(matrixFits(1144, 3, 0, 32), false);
});

test("matrixColumns gives hidden mixes the narrow column", () => {
  assert.equal(matrixColumns([false, false, true]), "20rem minmax(14rem, 1fr) minmax(14rem, 1fr) 8.5rem");
  assert.equal(matrixColumns([]), "20rem");
});
