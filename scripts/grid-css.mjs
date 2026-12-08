#!/usr/bin/env node
// Copies Grid's package/grid.css to apps/web/src/vendor/grid.css without the remote font imports, so the build
// makes no network request. Usage: node scripts/grid-css.mjs <path to grid package/grid.css>
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const source = process.argv[2];
if (!source) {
  console.error("usage: node scripts/grid-css.mjs <path to grid package/grid.css>");
  process.exit(1);
}

const target = join(dirname(fileURLToPath(import.meta.url)), "..", "apps", "web", "src", "vendor", "grid.css");
const css = readFileSync(source, "utf8")
  .split("\n")
  .filter((line) => !/^@import url\("https?:\/\//.test(line))
  .join("\n");

mkdirSync(dirname(target), { recursive: true });
writeFileSync(target, `/* Generated from Grid's package/grid.css by scripts/grid-css.mjs. Do not edit by hand. */\n${css}`);
console.log(`wrote ${target}`);
