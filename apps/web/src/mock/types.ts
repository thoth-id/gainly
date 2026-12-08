import type { Command, Meters, State } from "@app/client";
import type { Outcome } from "./outcome.ts";

export interface MockRequest {
  url: URL;
  method: string;
  body: BodyInit | null | undefined;
}

export interface MockFeature {
  initial?: () => Partial<State>;
  /** Runs a command and returns its outcome, or null when the command belongs to another feature. */
  apply?: (state: State, command: Command, now: number) => Outcome | null;
  settle?: (state: State) => void;
  tick?: (state: State, now: number) => boolean;
  meters?: (state: State, t: number, now: number) => Partial<Meters>;
  http?: (request: MockRequest, state: State, changed: () => void) => Promise<Response | null>;
}
