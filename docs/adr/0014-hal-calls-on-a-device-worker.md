# 0014. Core Audio HAL calls run on a device worker with a watchdog

- Status: Accepted
- Date: 2026-12-05

## Context

During the audio MVP a Core Audio call (`AudioDeviceCreateIOProcID` while creating a process tap) blocked the control thread once, and every API command timed out. A frozen control thread is the Wave Link failure Gainly exists to avoid (ADR-0002, ADR-0007).

## Decision

- HAL calls (opening and closing devices, creating and destroying taps and their aggregates, reading device and app lists) never run on the control thread.
- A device worker thread receives the desired topology, applies only the latest one when several queue up, retries failures every 5 s and reports results back as events.
- A watchdog flags any worker operation longer than 5 s in `engine.message`; the API, state broadcasts and meters keep working meanwhile. An operation longer than 90 s makes the app exit so launchd starts it again (ADR-0028).

## Consequences

- Commands answer in milliseconds even when the audio system hangs.
- Device and app lists refresh only when the worker reports (about every 2 s).
- A truly hung HAL call leaves that device unattached until it returns; the user sees which one.
