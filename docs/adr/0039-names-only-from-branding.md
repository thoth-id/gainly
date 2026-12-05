# 0039. Names only from branding.toml

- Status: Accepted
- Date: 2026-12-11
- Amends: ADR-0036 (where the `gainly` words of its update live)

## Context

ADR-0008 makes `branding.toml` the only source of names, but the product name and words built from it had spread into comments, test strings, temp folder names, cookie and env var names, Objective-C class names and web storage keys. A rebrand needed a text search, not one edit.

## Decision

- The product name, the reverse-DNS root and any word derived from them appear only in `branding.toml` and the files `scripts/brand.py` generates from it. README, the user-facing pages (`privacy.html`, `terms.html`), LICENSE and accepted ADRs are history or legal text and stay as written.
- Code, comments and tests are brand-neutral ("the app", "the core", "the driver") or read a generated constant (`branding::PRODUCT_NAME`, `PRODUCT_NAME` and the device UIDs in `apps/web/src/generated/brand.ts`). Comments that only restate code or name the product are deleted.
- Identifiers split in two:
  - Shared with other software, so they must be unique: the token cookie (cookies ignore ports on `127.0.0.1`), the env vars, the Discord RPC nonce prefix and the `data-*` attribute Pause media sets on web pages. They are built from `identity.code_name` in `branding.toml` and generated as Rust constants (`COOKIE_NAME`, `ENV_API_PORT`, `ENV_SUPPORT_DIR`, `NONCE_PREFIX`, `PAUSED_ATTRIBUTE`). Their values do not change, so nothing migrates.
  - Local to one process, page or build, so neutral names are enough: temp folder prefixes in tests (`app-...`), the drag type `application/x-app-channel`, the C++ define `TEAM_ID`, thread names, and the Objective-C classes `App*SampleDelegate`, `App*SampleOutput` and `AppOutputWindowDelegate` (objc2 needs a string literal for the class name, so it cannot be generated; the names live in one process and do not clash with ours).
- Web storage keys use one prefix, `app.`, defined in `apps/web/src/shared/storageKey.ts`. The shim in `apps/web/index.html` moves `gainly.*` and `mixer.*` keys to `app.*` once, keeps an existing `app.*` key (`gainly.` is read before `mixer.`) and deletes the old keys. It is the only place that names the old prefixes.

## Consequences

- A rebrand is one edit in `branding.toml` plus `python3 scripts/brand.py`; `--check` guards the generated files.
- The cookie, env vars and nonce keep their values, so an installed app and its LaunchAgent keep working.
- Settings saved by the web UI before this change are kept through the shim, per browser.
- The Objective-C class names changed; nothing stores them.
- Rejected: deriving the Objective-C class names from the bundle ID with a macro, because the attribute only takes a literal.
