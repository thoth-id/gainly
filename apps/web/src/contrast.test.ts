import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

const grid = readFileSync(new URL("./vendor/grid.css", import.meta.url), "utf8");
const tokens = readFileSync(new URL("./tokens.css", import.meta.url), "utf8");

type Tokens = Record<string, string>;

function block(css: string, header: string): Tokens {
  const start = css.indexOf(`${header} {`);
  assert.notEqual(start, -1, header);
  const out: Tokens = {};
  for (const m of css.slice(start, css.indexOf("}", start)).matchAll(/--([\w-]+):\s*([^;]+);/g)) {
    out[m[1] as string] = (m[2] as string).trim();
  }
  return out;
}

// Grid's tokens with the overrides of tokens.css on top; var(--x) references are resolved.
function resolve(base: Tokens, overrides: Tokens): Tokens {
  const raw = { ...base, ...overrides };
  const lookup = (name: string, depth = 0): string => {
    const value = raw[name];
    assert.ok(value !== undefined && depth < 8, `token ${name}`);
    const ref = /^var\(--([\w-]+)\)$/.exec(value);
    return ref && raw[ref[1] as string] !== undefined ? lookup(ref[1] as string, depth + 1) : value;
  };
  return Object.fromEntries(Object.keys(raw).map((name) => [name, lookup(name)]));
}

const light = resolve(block(grid, ':root,\n[data-theme="light"]'), { ...block(tokens, ":root"), ...block(tokens, ':root[data-theme="light"]') });
const dark = resolve(block(grid, '[data-theme="dark"]'), { ...block(tokens, ":root"), ...block(tokens, ':root[data-theme="dark"]') });

function luminance(hex: string): number {
  assert.match(hex, /^#[0-9a-fA-F]{6}$/, hex);
  const channel = (i: number): number => {
    const c = parseInt(hex.slice(1 + i * 2, 3 + i * 2), 16) / 255;
    return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * channel(0) + 0.7152 * channel(1) + 0.0722 * channel(2);
}

function ratio(a: string, b: string): number {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x) as [number, number];
  return (hi + 0.05) / (lo + 0.05);
}

function atLeast(tokens: Tokens, fg: string, bg: string, min: number): void {
  const r = ratio(tokens[fg] as string, tokens[bg] as string);
  assert.ok(r >= min, `${fg} on ${bg}: ${r.toFixed(2)} < ${min}`);
}

const SURFACES = ["bg", "surface"];
const STATUS = ["info", "success", "warning", "danger"];
const METER = ["meter-on", "meter-warn", "meter-clip"];

for (const [name, tokens] of [["light", light], ["dark", dark]] as const) {
  test(`${name}: ink, ink-muted and status colors reach 4.5:1 on bg and surface`, () => {
    for (const fg of ["ink", "ink-muted", "ink-subtle", ...STATUS]) {
      for (const bg of SURFACES) atLeast(tokens, fg, bg, 4.5);
    }
  });

  test(`${name}: each status color reaches 4.5:1 on its own tint`, () => {
    for (const fg of STATUS) atLeast(tokens, fg, `${fg}-bg`, 4.5);
  });

  test(`${name}: ink on the hover and pressed surfaces reaches 4.5:1`, () => {
    for (const fg of ["ink", "ink-muted"]) {
      for (const bg of ["surface-hover", "surface-pressed"]) atLeast(tokens, fg, bg, 4.5);
    }
  });

  test(`${name}: filled buttons reach 4.5:1`, () => {
    atLeast(tokens, "on-primary", "primary", 4.5);
    atLeast(tokens, "on-primary", "primary-hover", 4.5);
    atLeast(tokens, "on-danger", "danger", 4.5);
    atLeast(tokens, "on-danger", "danger-hover", 4.5);
  });

  test(`${name}: borders of controls, focus ring and meter cells reach 3:1 on bg and surface`, () => {
    for (const fg of ["line-strong", "focus", ...METER]) {
      for (const bg of SURFACES) atLeast(tokens, fg, bg, 3);
    }
  });
}
