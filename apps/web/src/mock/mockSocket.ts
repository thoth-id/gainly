import type { ClientMessage, ServerMessage, SocketFactory, SocketLike, State } from "@app/client";
import { registry } from "../features/index.ts";
import { createFakeCore } from "./fakeCore.ts";
import type { MockRequest } from "./types.ts";

function installFetch(state: State, changed: () => void): void {
  const realFetch = window.fetch.bind(window);
  window.fetch = async (input, init) => {
    const href = typeof input === "string" ? input : input instanceof URL ? input.href : input.url;
    const request: MockRequest = {
      url: new URL(href, location.href),
      method: (init?.method ?? (input instanceof Request ? input.method : "GET")).toUpperCase(),
      body: init?.body,
    };
    for (const feature of registry.mocks) {
      const response = await feature.http?.(request, state, changed);
      if (response) return response;
    }
    return realFetch(input, init);
  };
}

// One fake core per page, shared by reconnects like the real one.
export function mockSocketFactory(): SocketFactory {
  const core = createFakeCore(registry.mocks);
  const state = core.initialState();
  const listeners = new Set<(m: ServerMessage) => void>();
  installFetch(state, () => {
    state.revision += 1;
    listeners.forEach((fn) => fn({ type: "state", state: structuredClone(state) }));
  });

  return () => {
    let timer: ReturnType<typeof setInterval> | null = null;
    let closed = false;
    const socket: SocketLike = {
      send(data) {
        const msg = JSON.parse(data) as ClientMessage;
        const outcome = core.applyCommand(state, msg.command, performance.now());
        if (outcome.ok) state.revision += 1;
        const result: ServerMessage = outcome.ok
          ? { type: "result", id: msg.id, ok: true }
          : { type: "result", id: msg.id, ok: false, error: outcome.error };
        setTimeout(() => {
          emit(result);
          if (outcome.ok) emit({ type: "state", state: structuredClone(state) });
        }, 20);
      },
      close() {
        closed = true;
        listeners.delete(emit);
        if (timer) clearInterval(timer);
      },
      onopen: null,
      onmessage: null,
      onclose: null,
    };

    const emit = (m: ServerMessage): void => {
      if (!closed) socket.onmessage?.({ data: JSON.stringify(m) });
    };
    listeners.add(emit);

    setTimeout(() => {
      if (closed) return;
      socket.onopen?.();
      emit({ type: "hello", protocol: 1, product: state.product });
      emit({ type: "state", state: structuredClone(state) });
      timer = setInterval(() => {
        const now = performance.now();
        if (core.tick(state, now)) {
          state.revision += 1;
          emit({ type: "state", state: structuredClone(state) });
        }
        emit({ type: "meters", meters: core.meters(state, now / 1000, now) });
      }, 33);
    }, 100);

    return socket;
  };
}
