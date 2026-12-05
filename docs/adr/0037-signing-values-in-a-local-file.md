# 0037. Signing values in a local file

- Status: Accepted
- Date: 2026-12-08
- Amends: ADR-0008 (the team ID leaves `branding.toml`), ADR-0029 (where the driver gets the team ID)

## Context

The repository will be public. The Apple Team ID and the SHA-1 of the signing certificate were committed in `branding.toml`, the generated `branding.h`, `CMakeLists.txt` and `build-app.sh`. They are not secrets (every signed build shows the Team ID), but they tie the public code to one Apple developer account, and anyone building from source needs their own.

## Decision

- `team_id` and the codesign `identity` live in `signing.local.toml` at the repo root, which is gitignored. `signing.example.toml` is the tracked template.
- `scripts/signing.py <key>` prints one value and fails with a clear message when the file or the key is missing.
- The driver gets the team ID as the `GAINLY_TEAM_ID` compile definition from CMake's `TEAM_ID`, which `build.sh` reads from the local file. CMake refuses to configure without it. `CODESIGN_ID` defaults to empty (no signing).
- `build-app.sh` reads both values from the local file. `uninstall-app.sh` works without it.
- `app_group` and `camera_mach_service`, which start with the team ID, leave `branding.toml`; the virtual camera (deferred, ADR-0006) would build them from the team ID if it returns.

## Consequences

- No account-specific value is tracked. Do not put the team ID or the identity back in tracked files.
- Every checkout and worktree needs its own copy of `signing.local.toml`.
- A driver built with one team ID accepts only an app signed by that team.
