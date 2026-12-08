import type { ReactNode } from "react";
import { AnnounceProvider } from "../shared/announce.tsx";
import type { SocketFactory } from "@app/client";
import { NavigationProvider } from "./navigation.tsx";
import { Shell } from "./Shell.tsx";

export function App({ factory }: { factory: SocketFactory }): ReactNode {
  return (
    <AnnounceProvider>
      <NavigationProvider>
        <Shell factory={factory} />
      </NavigationProvider>
    </AnnounceProvider>
  );
}
