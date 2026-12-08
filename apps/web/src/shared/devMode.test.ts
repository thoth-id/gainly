import assert from "node:assert/strict";
import { test } from "node:test";
import { apiBase, copiedText, diagnosticFacts, parseDevMode, stateJson } from "./devMode.ts";
import { initialState } from "../mock/testCore.ts";

test("parseDevMode is on only for the stored flag", () => {
  assert.equal(parseDevMode("1"), true);
  assert.equal(parseDevMode(null), false);
  assert.equal(parseDevMode("true"), false);
});

test("copiedText names the id", () => {
  assert.equal(copiedText("com.apple.Safari"), "Copied com.apple.Safari");
});

test("apiBase and diagnosticFacts describe the connection", () => {
  assert.equal(apiBase("http://localhost:47811"), "http://localhost:47811/api/v1");
  const facts = new Map(diagnosticFacts(initialState(), "http://localhost:47811"));
  assert.equal(facts.get("API"), "http://localhost:47811/api/v1");
  assert.equal(facts.get("Sample rate"), "48000 Hz");
  assert.equal(facts.get("Driver installed"), "yes");
});

test("stateJson round-trips the state", () => {
  const state = initialState();
  assert.deepEqual(JSON.parse(stateJson(state)), state);
});
