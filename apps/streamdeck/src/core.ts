import { readFile } from "node:fs/promises";
import { homedir } from "node:os";
import { join } from "node:path";
import { brand } from "./generated/brand.ts";
import { Connection, backoffDelay, type Command, type ConnectionEvent, type Meters, type SocketLike, type State } from "@app/client";

const MAX_BACKOFF_MS = 5000;

type CoreEvent = ConnectionEvent;

export const API_ORIGIN = `http://127.0.0.1:${brand.apiPort}`;

async function openSocket(): Promise<SocketLike> {
	const token = (await readFile(tokenPath(), "utf8")).trim();
	const ws = new WebSocket(`ws://127.0.0.1:${brand.apiPort}/api/v1/ws?token=${encodeURIComponent(token)}`);
	const socket: SocketLike = {
		send: (data) => ws.send(data),
		close: () => ws.close(),
		onopen: null,
		onmessage: null,
		onclose: null,
	};
	ws.addEventListener("open", () => socket.onopen?.());
	ws.addEventListener("message", (event) => socket.onmessage?.(event));
	ws.addEventListener("close", () => socket.onclose?.());
	ws.addEventListener("error", () => ws.close());
	return socket;
}

// Single connection to the core. Holds the latest state and nothing else:
// views are rendered from it only (ADR-0007).
class Core {
	private readonly connection = new Connection(openSocket, (attempt) => backoffDelay(attempt, MAX_BACKOFF_MS, 0.5));

	get state(): State | null {
		return this.connected ? this.connection.state : null;
	}

	get meters(): Meters | null {
		return this.connection.meters;
	}

	get connected(): boolean {
		return this.connection.status === "online";
	}

	on(event: CoreEvent, listener: () => void): void {
		this.connection.on(event, listener);
	}

	start(): void {
		this.connection.start();
	}

	send(command: Command, onResult?: (error: string | undefined) => void): boolean {
		if (!this.connected) return false;
		void this.connection.send(command).then((result) => onResult?.(result.ok ? undefined : (result.error ?? "command failed")));
		return true;
	}
}

function tokenPath(): string {
	return join(homedir(), "Library", "Application Support", brand.supportDirName, "token");
}

export const core = new Core();
