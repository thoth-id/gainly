import assert from "node:assert/strict";
import { test } from "node:test";
import { Connection, backoffDelay, type Meters, type ServerMessage, type SocketLike, type State } from "./index.ts";

class FakeSocket implements SocketLike {
  sent: string[] = [];
  closed = false;
  onopen: (() => void) | null = null;
  onmessage: ((ev: { data: unknown }) => void) | null = null;
  onclose: (() => void) | null = null;
  send(data: string): void {
    this.sent.push(data);
  }
  close(): void {
    this.closed = true;
  }
  receive(message: ServerMessage): void {
    this.onmessage?.({ data: JSON.stringify(message) });
  }
  drop(): void {
    this.onclose?.();
  }
}

const state = (revision: number): State => ({ revision, product: "p" }) as State;
const hello = (protocol: number): ServerMessage => ({ type: "hello", protocol, product: "p" });
const flush = (): Promise<void> => new Promise((resolve) => setImmediate(resolve));

async function started(retryDelay?: (attempt: number) => number): Promise<{ connection: Connection; sockets: FakeSocket[] }> {
  const sockets: FakeSocket[] = [];
  const connection = new Connection(() => {
    const socket = new FakeSocket();
    sockets.push(socket);
    return socket;
  }, retryDelay);
  connection.start();
  await flush();
  return { connection, sockets };
}

test("backoffDelay grows and caps", () => {
  assert.equal(backoffDelay(0, 8000, 0.5), 500);
  assert.equal(backoffDelay(2, 8000, 0.5), 2000);
  assert.equal(backoffDelay(20, 8000, 0.5), 8000);
  assert.equal(backoffDelay(20, 5000, 0.5), 5000);
  assert.equal(backoffDelay(0, 8000, 0), 375);
  assert.equal(backoffDelay(0, 8000, 1), 625);
});

test("the connection is online after hello and state", async () => {
  const { connection, sockets } = await started();
  const socket = sockets[0] as FakeSocket;
  assert.equal(connection.status, "connecting");
  socket.receive(hello(1));
  socket.receive({ type: "state", state: state(1) });
  assert.equal(connection.status, "online");
  assert.equal(connection.state?.revision, 1);
  assert.equal(connection.fatal, null);
});

test("messages before a hello are ignored", async () => {
  const { connection, sockets } = await started();
  (sockets[0] as FakeSocket).receive({ type: "state", state: state(1) });
  assert.equal(connection.status, "connecting");
  assert.equal(connection.state, null);
});

test("an unsupported protocol sets fatal, closes the socket and retries", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const { connection, sockets } = await started(() => 100);
  const first = sockets[0] as FakeSocket;
  first.receive(hello(2));
  first.receive({ type: "state", state: state(1) });
  assert.equal(connection.fatal, "Unsupported protocol version 2");
  assert.equal(connection.status, "offline");
  assert.equal(connection.state, null);
  assert.ok(first.closed);
  t.mock.timers.tick(100);
  await flush();
  assert.equal(sockets.length, 2);
  (sockets[1] as FakeSocket).receive(hello(1));
  assert.equal(connection.fatal, null);
});

test("an older state is ignored and an equal or newer one is taken", async () => {
  const { connection, sockets } = await started();
  const socket = sockets[0] as FakeSocket;
  socket.receive(hello(1));
  socket.receive({ type: "state", state: state(5) });
  socket.receive({ type: "state", state: state(4) });
  assert.equal(connection.state?.revision, 5);
  socket.receive({ type: "state", state: state(5) });
  socket.receive({ type: "state", state: state(6) });
  assert.equal(connection.state?.revision, 6);
});

test("a new connection starts again from any revision", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const { connection, sockets } = await started(() => 10);
  const first = sockets[0] as FakeSocket;
  first.receive(hello(1));
  first.receive({ type: "state", state: state(9) });
  first.drop();
  assert.equal(connection.status, "offline");
  assert.equal(connection.state?.revision, 9);
  t.mock.timers.tick(10);
  await flush();
  const second = sockets[1] as FakeSocket;
  second.receive(hello(1));
  second.receive({ type: "state", state: state(1) });
  assert.equal(connection.status, "online");
  assert.equal(connection.state?.revision, 1);
});

test("a command resolves with its result", async () => {
  const { connection, sockets } = await started();
  const socket = sockets[0] as FakeSocket;
  assert.deepEqual(await connection.send({ type: "stopTalk" }), { ok: false, error: "Core is offline" });
  socket.receive(hello(1));
  socket.receive({ type: "state", state: state(1) });
  const ok = connection.send({ type: "stopTalk" });
  const failed = connection.send({ type: "pauseMedia" });
  assert.deepEqual(
    socket.sent.map((data) => JSON.parse(data)),
    [
      { type: "command", id: "1", command: { type: "stopTalk" } },
      { type: "command", id: "2", command: { type: "pauseMedia" } },
    ],
  );
  socket.receive({ type: "result", id: "2", ok: false, error: "no media" });
  socket.receive({ type: "result", id: "1", ok: true });
  assert.deepEqual(await ok, { ok: true });
  assert.deepEqual(await failed, { ok: false, error: "no media" });
});

test("a pending command fails when the connection drops", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const { connection, sockets } = await started();
  const socket = sockets[0] as FakeSocket;
  socket.receive(hello(1));
  socket.receive({ type: "state", state: state(1) });
  const pending = connection.send({ type: "stopTalk" });
  socket.drop();
  assert.deepEqual(await pending, { ok: false, error: "Core went offline" });
});

test("meters are kept while online and cleared when the connection drops", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const { connection, sockets } = await started();
  const socket = sockets[0] as FakeSocket;
  const meters: Meters = { channels: {}, mixes: { personal: [-120, -120], chat: [-120, -120], stream: [-120, -120] }, sends: {}, sounds: {}, effects: {} };
  const seen: unknown[] = [];
  connection.on("meters", () => seen.push(connection.meters));
  socket.receive(hello(1));
  socket.receive({ type: "meters", meters });
  assert.equal(connection.meters, null);
  socket.receive({ type: "state", state: state(1) });
  socket.receive({ type: "meters", meters });
  assert.deepEqual(connection.meters, meters);
  socket.drop();
  assert.equal(connection.meters, null);
  assert.deepEqual(seen, [meters, null]);
});

test("reconnects back off and reset after a state", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const delays: number[] = [];
  const { sockets } = await started((attempt) => {
    delays.push(attempt);
    return 50;
  });
  (sockets[0] as FakeSocket).drop();
  t.mock.timers.tick(50);
  await flush();
  (sockets[1] as FakeSocket).drop();
  t.mock.timers.tick(50);
  await flush();
  const third = sockets[2] as FakeSocket;
  third.receive(hello(1));
  third.receive({ type: "state", state: state(1) });
  third.drop();
  assert.deepEqual(delays, [0, 1, 0]);
});

test("a failed factory is retried", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  let calls = 0;
  const socket = new FakeSocket();
  const connection = new Connection(() => {
    if (++calls === 1) return Promise.reject(new Error("no token"));
    return socket;
  }, () => 20);
  connection.start();
  await flush();
  assert.equal(calls, 1);
  t.mock.timers.tick(20);
  await flush();
  assert.equal(calls, 2);
  socket.receive(hello(1));
  socket.receive({ type: "state", state: state(1) });
  assert.equal(connection.status, "online");
});

test("stop closes the socket and cancels the retry", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const { connection, sockets } = await started(() => 10);
  const first = sockets[0] as FakeSocket;
  first.drop();
  connection.stop();
  t.mock.timers.tick(100);
  await flush();
  assert.equal(sockets.length, 1);
  connection.start();
  await flush();
  assert.equal(sockets.length, 2);
  connection.stop();
  assert.ok((sockets[1] as FakeSocket).closed);
});

test("stop while the socket is still opening closes it when it arrives", async () => {
  const socket = new FakeSocket();
  let open: (value: SocketLike) => void = () => {};
  const connection = new Connection(() => new Promise<SocketLike>((resolve) => (open = resolve)));
  connection.start();
  connection.stop();
  open(socket);
  await flush();
  assert.ok(socket.closed);
});
