import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { test } from "node:test";
import { BADGE_SIZE, ICON_LG, ICON_MD, ICON_SM } from "./shared/sizes.ts";

const read = (name: string): string => readFileSync(new URL(`./${name}`, import.meta.url), "utf8");
const tokens = read("tokens.css");
const grid = read("vendor/grid.css");
const STYLESHEETS = readdirSync(new URL("./", import.meta.url), { recursive: true, encoding: "utf8" }).filter((file) => file.endsWith(".css") && file !== "tokens.css" && !file.startsWith("vendor/"));

function token(name: string): string {
  const m = tokens.match(new RegExp(`--${name}:\\s*([^;]+);`));
  assert.ok(m, name);
  return (m[1] as string).trim();
}

test("the smallest text token is 12px and the scale only grows", () => {
  const sizes = ["xs", "sm", "md", "lg", "xl", "2xl"].map((n) => parseFloat(token(`text-${n}`)));
  assert.equal(sizes[0], 0.75);
  assert.deepEqual([...sizes].sort((a, b) => a - b), sizes);
});

test("icon tokens match the sizes used for svg props", () => {
  assert.equal(token("icon-sm"), `${ICON_SM}px`);
  assert.equal(token("icon-md"), `${ICON_MD}px`);
  assert.equal(token("icon-lg"), `${ICON_LG}px`);
  assert.equal(token("badge-size"), `${BADGE_SIZE}px`);
  assert.ok(ICON_SM >= 16);
});

test("the click target token is 24 CSS px at the default text size", () => {
  assert.equal(parseFloat(token("target-min")) * 16, 24);
});

test("stylesheets take every font size from the text tokens", () => {
  for (const file of STYLESHEETS) {
    for (const [i, line] of read(file).split("\n").entries()) {
      const size = line.match(/font-size:\s*([^;]+);/)?.[1] ?? line.match(/font:\s*\S+\s+(\S+?)(?:\/\S+)?\s+var\(--font-/)?.[1];
      if (size === undefined || size === "inherit" || size === "100%") continue;
      assert.match(size, /^var\(--text-/, `${file}:${i + 1} ${line.trim()}`);
    }
  }
});

// Compact density sets --g-fs to 13px. Evaluates the few expressions Grid uses for font sizes.
function pixels(expr: string): number | null {
  const resolved = expr
    .replace(/var\(--(text-[\w]+)\)/g, (_, name: string) => token(name))
    .replace(/var\(--g-fs\)/g, "13px")
    .replace(/var\(--g-badge-fs,\s*(\d+)px\)/g, "$1px")
    .replace(/calc\(\s*(\d+)px\s*([+-])\s*(\d+)px\s*\)/g, (_, a: string, op: string, b: string) => `${op === "+" ? Number(a) + Number(b) : Number(a) - Number(b)}px`);
  const m = /^(\d+(?:\.\d+)?)(px|rem)$/.exec(resolved.trim());
  return m ? Number(m[1]) * (m[2] === "rem" ? 16 : 1) : null;
}

const GRID_CLASSES = ["btn", "badge", "kbd", "seg-item", "menu-item", "menu-kbd", "menu-label", "alert", "switch-row", "label", "hint", "error", "input", "code", "h1", "text"];

// base.css overrides the Grid rules that fall below 12px; an override replaces the vendor size for that selector.
const OVERRIDES = new Map<string, string>();
for (const [, selector, body] of read("base.css").replace(/\/\*[^*]*\*\//g, "").matchAll(/([^{}]+)\{([^{}]*)\}/g)) {
  const size = /font-size:\s*([^;]+)/.exec(body as string)?.[1];
  if (size !== undefined) OVERRIDES.set((selector as string).trim(), size);
}

test("the Grid classes we use never set a font size below 12px", () => {
  let checked = 0;
  for (const [, selector, body] of grid.matchAll(/([^{}]+)\{([^{}]*)\}/g)) {
    const names = [...(selector as string).matchAll(/\.g-([\w-]+)/g)].map((m) => (m[1] as string).split("--")[0] as string);
    if (names.length === 0 || !names.every((name) => GRID_CLASSES.includes(name))) continue;
    const size = OVERRIDES.get((selector as string).trim()) ?? /font-size:\s*([^;]+)/.exec(body as string)?.[1] ?? /font:\s*\S+\s+([^/\s]+(?:\s*[+-]\s*[^/\s]+)?)\//.exec(body as string)?.[1];
    if (size === undefined) continue;
    const px = pixels(size);
    if (px === null) continue;
    checked++;
    assert.ok(px >= 12, `${(selector as string).trim()} sets ${size} = ${px}px`);
  }
  assert.ok(checked > 10);
});
