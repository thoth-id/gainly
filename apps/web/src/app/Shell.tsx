import { useEffect, useMemo, useRef, useState, useSyncExternalStore, type ReactNode } from "react";
import { useAnnounce } from "../shared/announce.tsx";
import type { SocketFactory } from "@app/client";
import { CoreClient } from "../core/client.ts";
import { CoreProvider } from "../core/core.tsx";
import { registry, type ShortcutId } from "../features/index.ts";
import { PRODUCT_NAME } from "../generated/brand.ts";
import { MeterBus } from "../core/meterBus.ts";
import { Alert } from "../shared/ui/Alert.tsx";
import { Button } from "../shared/ui/Button.tsx";
import { useShortcut, useShortcutListener } from "../shared/hooks/useShortcuts.ts";
import { useNavigation } from "./navigation.tsx";
import { Sidebar } from "./Sidebar.tsx";
import { ViewHeader } from "./ViewHeader.tsx";

function GoToView({ shortcut, label, onGo }: { shortcut: ShortcutId; label: string; onGo: () => void }): ReactNode {
  const announce = useAnnounce();
  useShortcut(shortcut, () => {
    onGo();
    announce(label);
  });
  return null;
}

export function Shell({ factory }: { factory: SocketFactory }): ReactNode {
  const client = useMemo(() => new CoreClient(factory, new MeterBus()), [factory]);
  const snap = useSyncExternalStore(client.subscribe, client.getSnapshot);
  const announce = useAnnounce();
  const { view, navigate } = useNavigation();
  const [error, setError] = useState<string | null>(null);
  const mainRef = useRef<HTMLElement>(null);

  useEffect(() => {
    client.start();
    return () => client.stop();
  }, [client]);

  const { state, status, fatal } = snap;
  const online = status === "online";

  useEffect(() => {
    document.title = state?.product ?? PRODUCT_NAME;
  }, [state?.product]);

  useEffect(() => {
    if (!online) setError(null);
  }, [online]);

  const seen = useRef<string | null>(null);
  useEffect(() => {
    const text = status === "online" ? "Connected to the core" : status === "offline" ? "Core offline. Retrying." : null;
    if (text && seen.current !== null && seen.current !== status) announce(text);
    seen.current = status;
  }, [status, announce]);

  useEffect(() => {
    if (error) announce(error);
  }, [error, announce]);

  useEffect(() => {
    if (fatal) announce(fatal);
  }, [fatal, announce]);

  useShortcutListener();

  const active = registry.views.find((v) => v.id === view);
  const ActiveView = active?.component;

  const shell = (
    <div className="shell">
      <a
        className="skip-link"
        href="#main"
        onClick={(e) => {
          e.preventDefault();
          mainRef.current?.focus();
        }}
      >
        Skip to content
      </a>
      {registry.views.map(({ id, label, shortcut }) => (
        <GoToView key={id} shortcut={shortcut} label={label} onGo={() => navigate(id)} />
      ))}
      {state && registry.background.map((Background, i) => <Background key={i} />)}
      <Sidebar product={state?.product ?? PRODUCT_NAME} status={status} ready={state !== null} />
      <main id="main" ref={mainRef} tabIndex={-1} className="app">
        {(!online || fatal || error) && (
          <div className="page-alerts">
            {!online && (
              <Alert tone="warning" live={false}>
                {state
                  ? "Core offline. Controls are disabled until the connection comes back."
                  : status === "connecting"
                    ? "Connecting to the core..."
                    : "Core offline. Retrying..."}
              </Alert>
            )}
            {fatal && (
              <Alert tone="danger" live={false}>
                {fatal}
              </Alert>
            )}
            {error && (
              <Alert
                tone="danger"
                live={false}
                action={
                  <Button size="sm" onClick={() => setError(null)}>
                    Dismiss
                  </Button>
                }
              >
                {error}
              </Alert>
            )}
          </div>
        )}
        {state &&
          registry.coreProviders.reduceRight(
            (inner, Provider) => <Provider>{inner}</Provider>,
            <>
              <ViewHeader view={view} />
              <div className="page-body">
                {registry.pageTop.map((Top, i) => (
                  <Top key={i} />
                ))}
                {ActiveView && <ActiveView />}
                {registry.pageBottom.map((Bottom, i) => (
                  <Bottom key={i} />
                ))}
              </div>
            </>,
          )}
      </main>
    </div>
  );

  const content = state ? (
    <CoreProvider client={client} state={state} online={online} onError={setError}>
      {shell}
    </CoreProvider>
  ) : (
    shell
  );
  return registry.providers.reduceRight((inner, Provider) => <Provider>{inner}</Provider>, content);
}
