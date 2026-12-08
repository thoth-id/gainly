# 0022. Colored tiles for strip and edit dialog header icons

- Status: Superseded by ADR-0032
- Date: 2026-12-05
- Amends: ADR-0016

## Context

ADR-0016 removed solid color squares behind icons on the web. The Stream Deck keys kept them: a tile in the user color with a dark glyph. Side by side, the user preferred the Stream Deck look for the strip headers.

## Decision

- The icon in a channel or mix strip header, and the preview in the Edit dialog, is a rounded tile (22% radius) filled with the user color (`--hue-*`), with the glyph in `--on-hue` (white in light, near black in dark). With no color picked, the tile is `--surface-3` with the glyph in `--text`, like the Stream Deck neutral tile.
- Everywhere else (mix labels, Flow, Apps dialog, Listening to) icons stay outline only, in their color.
- `contrast.test.ts` checks `--on-hue` against every hue and `--text` against `--surface-3` at 3:1.

## Consequences

- The strip header matches the Stream Deck keys, so a channel is recognized the same way on both.
- Tiles are limited to headers so color still marks state elsewhere and the console does not fill with colored squares.
