# 0028. Exit when the device worker hangs, so launchd starts the app again

- Status: Accepted
- Date: 2026-12-06

## Context

ADR-0014 keeps Core Audio calls on the device worker and flags any call longer than 5 s in `engine.message`. It only reports. After two `killall coreaudiod` within a minute, the worker sat in one call for 13 to 77 s, four times, and the state it came back to was worse than a fresh start: alerts stopped reaching the Alerts channel until the app was restarted. The app runs as a LaunchAgent with `KeepAlive` on, so a restart is cheap, and a call that never returns would otherwise leave the app half working until the user notices.

## Decision

- The control thread (`Control::check_hang`, on every tick) asks the runtime whether the worker has been in one operation for longer than `HANG_AFTER`, 90 s. The operation is the one the worker marks as current (`Busy`); a worker that keeps finishing slow calls is not a hang.
- On a hang the control thread logs an error with the operation and how long it waited, saves the state if it is dirty, flushes the log file and exits the process with code 70 (`exit_for_restart` in `main.rs`). It calls `std::process::exit`, so no destructor runs: closing devices, removing listeners and restoring the system sounds device are Core Audio calls, and the one that hung may make them hang too.
- 90 s is above every call seen to come back by itself (13, 26, 29 and 77 s while coreaudiod restarted twice). A shorter limit, such as 20 s, would have restarted the app in three of those four cases, and the new process would meet the same coreaudiod and hang again. Startup does not need a longer limit: it never waits more than 3 s for the worker (`STARTUP_WAIT`).
- The limit counts time the Mac is awake: `Instant` stops during sleep on macOS, so a sleep does not look like a hang.
- Crash loops: the process has to hang for 90 s before it exits, so restarts are at least 90 s apart on top of launchd's own 10 s throttle. Each exit leaves the same error line in `~/Library/Logs/<support_dir_name>/core.<date>.log` and in `launchd.log` (stderr), which is where the exit reason is looked for.
- The state is saved atomically (temp file, `sync_all`, rename) 400 ms after a change, and a failed save is retried every 5 s, so after 90 s only a save that keeps failing could be lost; the exit path saves once more anyway.
- Only an operation the worker marks is watched. The control thread has no such check (see Consequences).

## Consequences

- A hang costs at most about 100 s of a half working app, then a restart of a few seconds: the API clients reconnect and the engine and every bridge start again. The system sounds device is not given back on this exit, like after a crash (ADR-0027); the next run takes it again.
- `engine.message` says "audio system is not responding: <operation>" from 5 s on; the app is restarted at 90 s.
- Not detected: a worker blocked in a call it does not mark (the code outside `Busy::enter`, a deadlock), and a control thread that hangs. The control thread would need a heartbeat watched from another thread, which is not built.
- Rejected: exiting after 20 s, for the reason above. Rejected: a separate watchdog thread, because the control thread already ticks every 33 ms and is the only owner of the state to save.
