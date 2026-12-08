import { useEffect, type ReactNode } from "react";
import { useAnnounce } from "../../shared/announce.tsx";
import { useCore } from "../../core/core.tsx";

export function EngineWatch(): ReactNode {
  const announce = useAnnounce();
  const running = useCore().state.engine.running;
  useEffect(() => {
    if (!running) announce("Audio engine stopped");
  }, [running, announce]);
  return null;
}
