# 0016. Visual language: signal-only color, dark first, self-hosted Geist

- Status: Superseded by ADR-0032
- Date: 2026-12-05

## Context

The web UI looked like a generic template: tinted backgrounds, solid colored icon tiles, shadows, filled accent buttons and a system font. A mixer is read at a glance while streaming, so color should mean something and the interface should be dense and calm. The web UI also has to work offline (ADR-0007: static files embedded in the core).

## Decision

- Color only for signal. Neutral surfaces and text everywhere; green (active, online, Me), amber (warning, Call) and coral (mute, error, live, Stream) mark state and the mixes. Blue is reserved for a fourth need. No gradients, glow, glass or shadows; 1px borders separate things. Solid color squares behind icons are gone.
- Dark first, with a derived light variant. The dark palette is the reference. The light palette keeps the same roles and hues, darkened so text reaches 4.5:1 on its surfaces. The light, dark and system switch stays. `contrast.test.ts` checks both.
- Geist (UI) and Geist Mono (numbers, values, labels, status) from the `geist` npm package, bundled by Vite as woff2. No CDN, so it works offline.
- User-picked channel and mix colors stay, but only as thin accents: a 2px top bar, the knob arc or fader fill, the icon, or a 6px square. Default mix colors are Me green, Call amber, Stream coral.
- The full rules are in `docs/design.md`.

## Consequences

- `IconTile` became `IconMark`; the `--tile-*` and `--on-tile-*` tokens became `--hue-*`. The shared icon palette script and the Stream Deck plugin are unchanged.
- The spec's control border `#2a2a30` is far below 3:1 against the surfaces. It is accepted for a dense look; `prefers-contrast: more` raises it, and the contrast test no longer checks control borders.
- The spec's label gray `#6e6e77` fails 4.5:1, so `--text-faint` is `#86868f`.
- Real app icons are a later step (an icon endpoint in the core); until then apps use the outline window glyph.
- Rejected: keeping a blue accent for selection and primary buttons. It reads as a default template brand color and competes with the signal colors.
- Rejected: loading fonts from a CDN. It breaks offline use and adds a third-party request to a local tool.
