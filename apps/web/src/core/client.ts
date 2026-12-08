import { Connection, type Command, type CommandResult, type ConnectionStatus, type SocketFactory, type SocketLike, type State } from "@app/client";
import type { MeterBus } from "./meterBus.ts";

interface Snapshot {
  status: ConnectionStatus;
  state: State | null;
  fatal: string | null;
}

export function realSocketFactory(): SocketFactory {
  return () => {
    const scheme = location.protocol === "https:" ? "wss" : "ws";
    const ws = new WebSocket(`${scheme}://${location.host}/api/v1/ws`);
    const s: SocketLike = {
      send: (d) => ws.send(d),
      close: () => ws.close(),
      onopen: null,
      onmessage: null,
      onclose: null,
    };
    ws.onopen = () => s.onopen?.();
    ws.onmessage = (ev) => s.onmessage?.(ev);
    ws.onclose = () => s.onclose?.();
    return s;
  };
}

export class CoreClient {
  private readonly connection: Connection;
  private listeners = new Set<() => void>();
  private snap: Snapshot = { status: "connecting", state: null, fatal: null };

  constructor(
    factory: SocketFactory,
    readonly meters: MeterBus,
  ) {
    this.connection = new Connection(factory);
    this.connection.on("state", () => {
      const { status, state, fatal } = this.connection;
      this.snap = { status, state, fatal };
      this.listeners.forEach((fn) => fn());
    });
    this.connection.on("meters", () => {
      const latest = this.connection.meters;
      if (latest === null || !document.hidden) this.meters.set(latest);
    });
  }

  subscribe = (fn: () => void): (() => void) => {
    this.listeners.add(fn);
    return () => this.listeners.delete(fn);
  };

  getSnapshot = (): Snapshot => this.snap;

  start(): void {
    this.connection.start();
  }

  stop(): void {
    this.connection.stop();
  }

  send(command: Command): Promise<CommandResult> {
    return this.connection.send(command);
  }
}
