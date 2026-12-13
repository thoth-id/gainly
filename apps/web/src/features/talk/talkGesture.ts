/** A press shorter than this latches the talk, like the Stream Deck Talk key. */
export const TAP_MS = 300;

export type TalkDown = "start" | "stop" | "ignore";
export type TalkUp = "latch" | "stop" | "none";

/**
 * Decides tap or hold for one talk button. A press shorter than TAP_MS latches the talk and the next press ends
 * it. A second down before the up (key repeat) is ignored. The clock is injected so tests do not wait.
 */
export class TalkGesture {
  private readonly now: () => number;
  private downAt: number | null = null;
  private endsLatch = false;

  constructor(now: () => number = Date.now) {
    this.now = now;
  }

  get held(): boolean {
    return this.downAt !== null;
  }

  /** latchedHere: a latched talk from this button is running. That press only ends it. */
  down(latchedHere: boolean): TalkDown {
    if (this.downAt !== null) return "ignore";
    this.downAt = this.now();
    this.endsLatch = latchedHere;
    return latchedHere ? "stop" : "start";
  }

  up(): TalkUp {
    const downAt = this.downAt;
    this.downAt = null;
    if (downAt === null || this.endsLatch) return "none";
    return this.now() - downAt < TAP_MS ? "latch" : "stop";
  }

  /** The pointer or the window was lost mid-press: a held talk ends, and it never latches. */
  cancel(): TalkUp {
    const held = this.downAt !== null && !this.endsLatch;
    this.downAt = null;
    return held ? "stop" : "none";
  }
}
