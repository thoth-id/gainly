import type { ClientMessage } from "./generated/ClientMessage.ts";
import type { Command } from "./generated/Command.ts";
import type { Meters } from "./generated/Meters.ts";
import type { ServerMessage } from "./generated/ServerMessage.ts";
import type { State } from "./generated/State.ts";
import { PROTOCOL_VERSION } from "./protocol.ts";

export interface SocketLike {
  send(data: string): void;
  close(): void;
  onopen: (() => void) | null;
  onmessage: ((ev: { data: unknown }) => void) | null;
  onclose: (() => void) | null;
}

export type SocketFactory = () => SocketLike | Promise<SocketLike>;

export type ConnectionStatus = "connecting" | "online" | "offline";
export type ConnectionEvent = "state" | "meters";

export interface CommandResult {
  ok: boolean;
  error?: string;
}

/** Exponential delay from 500 ms up to `maxMs`, spread by +-25% around `random` = 0.5. */
export function backoffDelay(attempt: number, maxMs: number, random: number = Math.random()): number {
  const base = Math.min(maxMs, 500 * 2 ** attempt);
  return Math.round(base * (0.75 + 0.5 * random));
}

/**
 * One connection to the core: hello and protocol check, state with a revision guard, meters,
 * command results and reconnects. The socket comes from a factory, so it runs in a browser and in Node.
 * The last state is kept while offline; `status` tells whether it is current.
 */
export class Connection {
  status: ConnectionStatus = "connecting";
  state: State | null = null;
  meters: Meters | null = null;
  fatal: string | null = null;

  private socket: SocketLike | null = null;
  private helloSeen = false;
  private revision: number | null = null;
  private retry: ReturnType<typeof setTimeout> | null = null;
  private attempt = 0;
  private nextId = 1;
  private generation = 0;
  private stopped = true;
  private pending = new Map<string, (result: CommandResult) => void>();
  private listeners = new Map<ConnectionEvent, Set<() => void>>();

  private readonly factory: SocketFactory;
  private readonly retryDelay: (attempt: number) => number;

  constructor(factory: SocketFactory, retryDelay: (attempt: number) => number = (attempt) => backoffDelay(attempt, 8000)) {
    this.factory = factory;
    this.retryDelay = retryDelay;
  }

  /** "state" fires on any change of status, state or fatal; "meters" when the meters change or clear. */
  on(event: ConnectionEvent, listener: () => void): () => void {
    const set = this.listeners.get(event) ?? new Set();
    set.add(listener);
    this.listeners.set(event, set);
    return () => set.delete(listener);
  }

  start(): void {
    this.stopped = false;
    void this.open();
  }

  stop(): void {
    this.stopped = true;
    this.generation++;
    if (this.retry) clearTimeout(this.retry);
    this.retry = null;
    this.detach();
  }

  send(command: Command): Promise<CommandResult> {
    const socket = this.socket;
    if (!socket || this.status !== "online") return Promise.resolve({ ok: false, error: "Core is offline" });
    const id = String(this.nextId++);
    const message: ClientMessage = { type: "command", id, command };
    return new Promise((resolve) => {
      this.pending.set(id, resolve);
      socket.send(JSON.stringify(message));
    });
  }

  private emit(event: ConnectionEvent): void {
    this.listeners.get(event)?.forEach((listener) => listener());
  }

  private update(patch: Partial<Pick<Connection, "status" | "state" | "fatal">>): void {
    Object.assign(this, patch);
    this.emit("state");
  }

  private detach(): void {
    const socket = this.socket;
    this.socket = null;
    if (socket) {
      socket.onopen = socket.onmessage = socket.onclose = null;
      socket.close();
    }
    if (this.meters !== null) {
      this.meters = null;
      this.emit("meters");
    }
    this.pending.forEach((resolve) => resolve({ ok: false, error: "Core went offline" }));
    this.pending.clear();
  }

  private lost(): void {
    this.detach();
    this.update({ status: "offline" });
    this.scheduleRetry();
  }

  private scheduleRetry(): void {
    if (this.retry || this.stopped) return;
    this.retry = setTimeout(() => {
      this.retry = null;
      void this.open();
    }, this.retryDelay(this.attempt++));
  }

  private async open(): Promise<void> {
    if (this.stopped || this.socket) return;
    const generation = this.generation;
    let socket: SocketLike;
    try {
      socket = await this.factory();
    } catch {
      if (generation === this.generation) this.scheduleRetry();
      return;
    }
    if (generation !== this.generation) {
      socket.close();
      return;
    }
    this.socket = socket;
    this.helloSeen = false;
    this.revision = null;
    socket.onmessage = (event) => this.onMessage(event.data);
    socket.onclose = () => this.lost();
  }

  private onMessage(data: unknown): void {
    if (typeof data !== "string") return;
    let message: ServerMessage;
    try {
      message = JSON.parse(data) as ServerMessage;
    } catch {
      return;
    }
    if (message.type === "hello") {
      if (message.protocol === PROTOCOL_VERSION) {
        this.helloSeen = true;
        this.update({ fatal: null });
      } else {
        this.update({ fatal: `Unsupported protocol version ${message.protocol}` });
        this.lost();
      }
      return;
    }
    if (!this.helloSeen) return;
    switch (message.type) {
      case "state":
        if (this.revision !== null && message.state.revision < this.revision) return;
        this.revision = message.state.revision;
        this.attempt = 0;
        this.update({ status: "online", state: message.state });
        return;
      case "meters":
        if (this.status !== "online") return;
        this.meters = message.meters;
        this.emit("meters");
        return;
      case "result": {
        const resolve = this.pending.get(message.id);
        this.pending.delete(message.id);
        resolve?.(message.error === undefined ? { ok: message.ok } : { ok: message.ok, error: message.error });
        return;
      }
    }
  }
}
