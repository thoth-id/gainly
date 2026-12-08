import assert from "node:assert/strict";
import { test } from "node:test";
import { buildRegistry } from "./registry.ts";
import type { FeatureModule, ViewSpec } from "./types.ts";

const view = (id: string, label: string): ViewSpec => ({ id, label, icon: "tune", description: () => "", component: () => null });
const noop = (): null => null;

const one: FeatureModule = { id: "one", order: 2, views: [view("a", "Alpha")], shortcuts: [{ id: "x", spec: { kind: "key", key: "x" }, keys: ["X"], description: "Do x" }] };
const two: FeatureModule = {
  id: "two",
  order: 1,
  views: [view("b", "Beta"), view("c", "Gamma")],
  shortcuts: [
    { id: "y", global: true, spec: { kind: "key", key: "y" }, keys: ["Y"], description: "Do y" },
    { id: "h", global: true, first: true, spec: { kind: "key", key: "h" }, keys: ["H"], description: "Help" },
  ],
};

test("views take the digit keys in feature order", () => {
  const { views, shortcuts } = buildRegistry([one, two]);
  assert.deepEqual(views.map((v) => [v.id, v.key, v.shortcut]), [["b", "1", "show:b"], ["c", "2", "show:c"], ["a", "3", "show:a"]]);
  assert.deepEqual(shortcuts.slice(1, 4).map((d) => [d.id, d.keys, d.description]), [["show:b", ["1"], "Go to Beta"], ["show:c", ["2"], "Go to Gamma"], ["show:a", ["3"], "Go to Alpha"]]);
});

test("shortcuts group under Everywhere or the feature's first view", () => {
  const { groups } = buildRegistry([one, two]);
  assert.deepEqual(groups.map((g) => [g.title, g.shortcuts.map((d) => d.id)]), [["Everywhere", ["h", "show:b", "show:c", "show:a", "y"]], ["Alpha", ["x"]]]);
});

test("slots join in feature order and sort by their own order", () => {
  const first = { id: "first", order: 20, when: "ready" as const, component: noop };
  const second = { id: "second", order: 10, when: "ready" as const, component: noop };
  const { sidebar, pageTop } = buildRegistry([
    { id: "p", order: 1, sidebar: [first], pageTop: [noop] },
    { id: "q", order: 2, sidebar: [second] },
  ]);
  assert.deepEqual(sidebar.map((b) => b.id), ["second", "first"]);
  assert.equal(pageTop.length, 1);
});

test("duplicate ids and keys are refused", () => {
  assert.throws(() => buildRegistry([one, { ...one, id: "again", views: [] }]), /duplicate shortcut "x"/);
  assert.throws(() => buildRegistry([one, { ...two, id: "one" }]), /duplicate feature "one"/);
  assert.throws(() => buildRegistry([one, { id: "three", order: 3, views: [view("a", "Again")] }]), /duplicate view "a"/);
  const clash: FeatureModule = { id: "clash", order: 4, shortcuts: [{ id: "z", spec: { kind: "key", key: "x" }, keys: ["X"], description: "Also x" }] };
  assert.throws(() => buildRegistry([one, clash]), /duplicate shortcut key/);
});
