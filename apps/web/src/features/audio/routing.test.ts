import assert from "node:assert/strict";
import { test } from "node:test";
import type { Channel } from "@app/client";
import { appHome, buildApps, groupApps, iconRowSplit, overrideTarget, withGhost, type AppItem } from "./routing.ts";

const send = { volume: 1, muted: false };
const sends = { personal: send, chat: send, stream: send };
const appearance = { icon: null, color: null };
const capture = { active: false, reasons: [] };
const channels: Channel[] = [
  { id: "mic", name: "Mic", kind: "mic", sends, appearance, capture },
  { id: "system", name: "System", kind: "system", sends, appearance, capture },
  { id: "app-1", name: "Music", kind: "app", sends, appearance, capture },
];

test("buildApps merges running apps and overrides, sorted by name", () => {
  const apps = buildApps(
    [
      { bundleId: "b", name: "Safari", pid: 1 },
      { bundleId: "a", name: "Spotify", pid: 2 },
    ],
    [
      { bundleId: "a", appName: "Spotify", channelId: "app-1", active: true },
      { bundleId: "z", appName: "Discord", channelId: "app-1", active: false },
    ],
  );
  assert.deepEqual(
    apps.map((a) => [a.name, a.running, a.channelId]),
    [
      ["Discord", false, "app-1"],
      ["Safari", true, null],
      ["Spotify", true, "app-1"],
    ],
  );
});

test("groupApps puts unrouted apps in the System channel", () => {
  const apps = buildApps(
    [{ bundleId: "b", name: "Safari", pid: 1 }],
    [{ bundleId: "a", appName: "Spotify", channelId: "app-1", active: true }],
  );
  const { byChannel, orphans } = groupApps(apps, channels);
  assert.deepEqual(byChannel.get("system")?.map((a) => a.name), ["Safari"]);
  assert.deepEqual(byChannel.get("app-1")?.map((a) => a.name), ["Spotify"]);
  assert.equal(orphans.length, 0);
});

test("groupApps keeps apps visible without a System channel", () => {
  const apps = buildApps([{ bundleId: "b", name: "Safari", pid: 1 }], []);
  assert.equal(groupApps(apps, channels.filter((c) => c.kind !== "system")).orphans.length, 1);
});

test("overrideTarget removes the override for System", () => {
  assert.equal(overrideTarget("system", channels), null);
  assert.equal(overrideTarget("app-1", channels), "app-1");
});

test("appHome falls back to System for unknown channels", () => {
  const [app] = buildApps([], [{ bundleId: "a", appName: "A", channelId: "gone", active: false }]);
  assert.ok(app);
  assert.equal(appHome(app, channels), "system");
});

test("withGhost places the dragged app in name order, once", () => {
  const app = (bundleId: string, name: string): AppItem => ({ bundleId, name, iconVersion: null, running: true, channelId: null, active: false });
  const list = [app("a", "Discord"), app("c", "Zoom")];
  assert.deepEqual(
    withGhost(list, app("b", "Safari")).map((a) => [a.name, a.ghost]),
    [["Discord", false], ["Safari", true], ["Zoom", false]],
  );
  assert.equal(withGhost(list, list[0]).length, 2);
  assert.equal(withGhost(list, null).some((a) => a.ghost), false);
});

test("iconRowSplit shows every icon when they fit and reserves a slot for +K otherwise", () => {
  assert.deepEqual(iconRowSplit(0, 4), { shown: 0, hidden: 0 });
  assert.deepEqual(iconRowSplit(4, 4), { shown: 4, hidden: 0 });
  assert.deepEqual(iconRowSplit(5, 4), { shown: 3, hidden: 2 });
  assert.deepEqual(iconRowSplit(9, 4), { shown: 3, hidden: 6 });
});
