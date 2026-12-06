# 0003. Real-time audio engine clocked by the virtual device

- Status: Accepted
- Date: 2026-12-04

## Context

Wave Link drops and glitches audio. Typical causes are locks, allocations or syscalls on the IO thread, and clock drift between devices that run on different crystals. Gainly must keep running when the headset is unplugged, the Mac sleeps or a device is switched.

## Decision

- The engine runs inside the IO callback of the hidden loopback device that feeds the virtual mic (ADR-0004). That clock belongs to our driver, so it never disappears; the engine never stops because a real device is missing.
- Every real device (headset mic, headphones) and every process tap is bridged through a lock-free SPSC ring buffer (`rtrb`) plus a drift-compensating resampler (`rubato`) driven by a fill-level control loop. A missing device reads as silence.
- On the IO thread: no locks, no allocation, no syscalls, no logging. Enforced with `assert_no_alloc` in debug builds and in tests.
- Control to audio: commands go through an `rtrb` queue; parameters (gain, mute) are atomics with per-block smoothing. Replaced graphs are built off-thread, swapped in through the queue and sent back on a second queue to be freed off-thread.
- Audio to control: meters and xrun counters are atomics read by a 30 Hz task that pushes them to clients.
- The IO thread joins the device's OS workgroup (`kAudioDevicePropertyIOThreadOSWorkgroup`) so the scheduler treats it as real-time.
- Device changes (hot-plug, sleep, wake, default change) are handled on a control thread that rebuilds one bridge at a time and crossfades.

## Consequences

- Hot-plug and sleep never interrupt the virtual mic; they only silence one channel.
- Every real device adds ring-buffer latency (target under 10 ms per bridge, checked when the driver is tested).
- The engine code is portable: only device IO and taps are platform adapters.
- Rejected: mixing in the real output device's callback. Unplugging headphones would stop the virtual mic.
- Rejected: `cpal` for device IO. No process taps, weak hot-plug notifications and no workgroup access on macOS.
