import { createContext, useCallback, useContext, useMemo, useState, type ReactNode } from "react";

type Announce = (message: string) => void;

const AnnounceContext = createContext<Announce>(() => {});

export function useAnnounce(): Announce {
  return useContext(AnnounceContext);
}

// One polite live region for status changes; visible banners carry no alert role of their own.
export function AnnounceProvider({ children }: { children: ReactNode }): ReactNode {
  const [message, setMessage] = useState("");
  const announce = useCallback<Announce>((text) => setMessage(text), []);
  const value = useMemo(() => announce, [announce]);
  return (
    <AnnounceContext.Provider value={value}>
      {children}
      <div className="sr-only" role="status" aria-live="polite" aria-atomic="true">
        {message}
      </div>
    </AnnounceContext.Provider>
  );
}
