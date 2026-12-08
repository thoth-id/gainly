import { createContext, useCallback, useContext, useMemo, type ReactNode } from "react";
import type { CoreClient } from "./client.ts";
import type { Command, CommandResult, State } from "@app/client";
import type { MeterBus } from "./meterBus.ts";

interface CoreApi {
  state: State;
  online: boolean;
  meters: MeterBus;
  send: (command: Command) => Promise<CommandResult>;
}

const CoreContext = createContext<CoreApi | null>(null);

export function useCore(): CoreApi {
  const api = useContext(CoreContext);
  if (!api) throw new Error("useCore outside CoreProvider");
  return api;
}

interface ProviderProps {
  client: CoreClient;
  state: State;
  online: boolean;
  onError: (message: string | null) => void;
  children: ReactNode;
}

export function CoreProvider({ client, state, online, onError, children }: ProviderProps): ReactNode {
  const send = useCallback(
    async (command: Command): Promise<CommandResult> => {
      const result = await client.send(command);
      onError(result.ok ? null : (result.error ?? "Command failed"));
      return result;
    },
    [client, onError],
  );
  const api = useMemo<CoreApi>(
    () => ({ state, online, meters: client.meters, send }),
    [state, online, client, send],
  );
  return <CoreContext.Provider value={api}>{children}</CoreContext.Provider>;
}
