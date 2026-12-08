import { createContext, useCallback, useContext, useEffect, useMemo, useState, type ReactNode } from "react";
import { registry, type ViewId } from "../features/index.ts";

interface Navigation {
  view: ViewId;
  payload: unknown;
}

interface NavigationApi extends Navigation {
  /** Opens a view; the payload reaches that view through useViewPayload. */
  navigate: (view: ViewId, payload?: unknown) => void;
  clearPayload: () => void;
}

const NavigationContext = createContext<NavigationApi | null>(null);

export function NavigationProvider({ children }: { children: ReactNode }): ReactNode {
  const [current, setCurrent] = useState<Navigation>({ view: firstView(), payload: null });
  const navigate = useCallback((view: ViewId, payload: unknown = null): void => setCurrent({ view, payload }), []);
  const clearPayload = useCallback((): void => setCurrent((c) => ({ ...c, payload: null })), []);
  const value = useMemo<NavigationApi>(() => ({ ...current, navigate, clearPayload }), [current, navigate, clearPayload]);
  return <NavigationContext.Provider value={value}>{children}</NavigationContext.Provider>;
}

function firstView(): ViewId {
  const first = registry.views[0];
  if (!first) throw new Error("no feature offers a view");
  return first.id;
}

export function useNavigation(): NavigationApi {
  const api = useContext(NavigationContext);
  if (!api) throw new Error("useNavigation outside NavigationProvider");
  return api;
}

export function useNavigate(): NavigationApi["navigate"] {
  return useNavigation().navigate;
}

/** Runs `onPayload` once when another view opens this one with a payload, after this view has rendered. */
export function useViewPayload<T>(view: ViewId, onPayload: (payload: T) => void): void {
  const { view: current, payload, clearPayload } = useNavigation();
  useEffect(() => {
    if (current !== view || payload === null) return;
    onPayload(payload as T);
    clearPayload();
  }, [current, payload, view, clearPayload]);
}
