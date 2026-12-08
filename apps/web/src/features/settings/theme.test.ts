import assert from "node:assert/strict";
import { test } from "node:test";
import { applyThemePref, followSystemTheme, nextThemePref, parseThemePref, resolveTheme } from "./theme.ts";

test("parseThemePref falls back to system", () => {
  assert.equal(parseThemePref("dark"), "dark");
  assert.equal(parseThemePref("light"), "light");
  assert.equal(parseThemePref("system"), "system");
  assert.equal(parseThemePref(null), "system");
  assert.equal(parseThemePref("blue"), "system");
});

test("resolveTheme follows the system only for system", () => {
  assert.equal(resolveTheme("system", true), "dark");
  assert.equal(resolveTheme("system", false), "light");
  assert.equal(resolveTheme("light", true), "light");
  assert.equal(resolveTheme("dark", false), "dark");
});

test("nextThemePref cycles system, light, dark", () => {
  assert.equal(nextThemePref("system"), "light");
  assert.equal(nextThemePref("light"), "dark");
  assert.equal(nextThemePref("dark"), "system");
});

function stubBrowser(systemDark: boolean): { attr: () => string | null; setSystem: (dark: boolean) => void; listeners: () => number } {
  let dark = systemDark;
  let attr: string | null = null;
  const handlers = new Set<() => void>();
  Object.assign(globalThis, {
    document: { documentElement: { setAttribute: (_: string, v: string) => (attr = v) } },
    matchMedia: () => ({
      get matches() {
        return dark;
      },
      addEventListener: (_: string, h: () => void) => handlers.add(h),
      removeEventListener: (_: string, h: () => void) => handlers.delete(h),
    }),
  });
  return {
    attr: () => attr,
    setSystem: (next) => {
      dark = next;
      handlers.forEach((h) => h());
    },
    listeners: () => handlers.size,
  };
}

test("applyThemePref always sets the resolved theme", () => {
  const env = stubBrowser(true);
  applyThemePref("system");
  assert.equal(env.attr(), "dark");
  applyThemePref("light");
  assert.equal(env.attr(), "light");
});

test("followSystemTheme tracks the system only while the pref is system", () => {
  const env = stubBrowser(false);
  const stop = followSystemTheme("system");
  env.setSystem(true);
  assert.equal(env.attr(), "dark");
  stop();
  assert.equal(env.listeners(), 0);
  followSystemTheme("light")();
  assert.equal(env.listeners(), 0);
});
