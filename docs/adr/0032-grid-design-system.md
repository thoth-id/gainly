# 0032. Web UI on the Grid design system

- Status: Accepted
- Date: 2026-12-06
- Supersedes: ADR-0016, ADR-0022

## Context

ADR-0016 gave the web UI a dark console look with Geist, rounded cards and user-picked colors for channels and mixes; ADR-0022 added colored icon tiles in strip headers. The user designed a new look on their own Grid design system (square, shared 1px lines, neutral surfaces) and approved mockups for every view. Grid is published as an artifact with `package/grid.css` (tokens and `g-*` component styles) and React components on `window.Grid`. The web UI must keep working offline (ADR-0007) and keep its accessibility rules.

## Decision

- Grid look: square corners, neighbours share one 1px `line` instead of gaps and shadows (`shadow-pop` only on floating layers), neutral surfaces, color only for state (`success`, `warning`, `danger`, `info`), sentence case, no uppercase labels.
- Styles come from Grid's `package/grid.css`, vendored in `apps/web/src/vendor/grid.css` by `scripts/grid-css.mjs`, which only strips the remote font `@import`s. Components are rebuilt in the codebase on the `g-*` classes; `window.Grid` is never loaded at runtime. Gainly-only tokens (meter colors, text and target sizes) live in `apps/web/src/tokens.css`.
- Fonts: IBM Plex Sans and IBM Plex Mono from `@fontsource/ibm-plex-sans` and `@fontsource/ibm-plex-mono` (OFL), bundled by Vite. No CDN.
- Icons: Material Symbols Sharp, filled. `scripts/icons.mjs` copies the SVG paths from `@material-symbols/svg-400` (Apache-2.0, dev dependency) into the generated icon files for the web and the Stream Deck plugin, so both draw the same glyphs. No icon font.
- Channel and mix user colors are no longer shown, on the web or the Stream Deck: mixes are told apart by icon and name. The `color` field stays in the stored state, unused, so it can come back without a migration.
- Navigation is a left sidebar (Audio, Flow, Soundboard, Video, Devices, Now playing on keys 1 to 6) with mic status, Talk, Privacy and engine status at the bottom and a settings popover (theme, developer mode). Video scenes move to F1 to F9.
- Audio is a send matrix: rows are channels, columns are visible mixes, each cell one send. The Faders/Knobs switch only swaps the control in each cell.
- Volume is shown in percent (0 to 100) everywhere, like the Stream Deck.
- The rules are in `docs/design.md`.

## Consequences

- `geist` and `lucide-react` are removed. Every icon goes through one `Icon` component fed by the generated SVG paths.
- The color picker leaves the Edit dialog; colored tiles and `--hue-*` tokens are gone.
- `contrast.test.ts` checks the Grid tokens (both themes) plus the Gainly tokens; `sizes.test.ts` keeps the 12px text and 24px target minimums, which are stricter than Grid's compact density in places (Grid allows 28px controls, Gainly keeps them, and 24px is the floor).
- The light theme is Grid's white palette, not the warm gray of ADR-0016.
- Rejected: loading `window.Grid` at runtime (an extra 380 KB script, a second React tree and no offline build), the Google Fonts links in Grid's stylesheet (offline), and a Material Symbols icon font (several MB unless subset, and the Stream Deck needs SVGs anyway).
- Rejected for now: renaming mixes and a small color tag for channels (asked 2026-12-06, the user kept names fixed and colors off).
