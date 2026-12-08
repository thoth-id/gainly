import { Icon } from "./ui/Icon.tsx";
import { createContext, useCallback, useContext, useMemo, useState, type ReactNode } from "react";
import { useAnnounce } from "./announce.tsx";
import { copiedText } from "./devMode.ts";
import { Dialog } from "./ui/Dialog.tsx";
import { useContextMenu, type ContextMenu, type MenuItem } from "./ui/Menu.tsx";
import { IconButton } from "./ui/IconButton.tsx";
import { ICON_SM } from "./sizes.ts";

interface DevModeApi {
  enabled: boolean;
  copy: (text: string, label?: string) => void;
  show: (id: string) => void;
}

const DevModeContext = createContext<DevModeApi>({ enabled: false, copy: () => {}, show: () => {} });

export function useDevMode(): DevModeApi {
  return useContext(DevModeContext);
}

export function DevModeProvider({ enabled, children }: { enabled: boolean; children: ReactNode }): ReactNode {
  const announce = useAnnounce();
  const [shown, setShown] = useState<string | null>(null);
  const copy = useCallback(
    (text: string, label?: string): void => {
      navigator.clipboard.writeText(text).then(
        () => announce(label ?? copiedText(text)),
        () => announce("Could not copy"),
      );
    },
    [announce],
  );
  const value = useMemo<DevModeApi>(() => ({ enabled, copy, show: setShown }), [enabled, copy]);
  return (
    <DevModeContext.Provider value={value}>
      {children}
      {shown !== null && (
        <Dialog title="Show ID" onClose={() => setShown(null)} size="sm">
          <div className="showid">
            <code className="g-code showid-value">{shown}</code>
            <IconButton icon="content_copy" label="Copy ID" onClick={() => copy(shown)} />
          </div>
        </Dialog>
      )}
    </DevModeContext.Provider>
  );
}

export function DevId({ id, className = "" }: { id: string; className?: string }): ReactNode {
  const { enabled, copy } = useDevMode();
  if (!enabled) return null;
  return (
    <button type="button" className={`dev-id ${className}`.trim()} title={`${id} (click to copy)`} aria-label={`Copy ID ${id}`} onClick={() => copy(id)}>
      <span className="truncate dev-id-text">{id}</span>
      <Icon name="content_copy" size={ICON_SM} />
    </button>
  );
}

export function useIdItems(id: string, separated = true): MenuItem[] {
  const { enabled, copy, show } = useDevMode();
  return enabled
    ? [
        ...(separated ? [{ kind: "separator" as const }] : []),
        { label: "Copy ID", icon: "content_copy", hint: "Dev", onSelect: () => copy(id) },
        { label: "Show ID", icon: "visibility", hint: "Dev", onSelect: () => show(id) },
      ]
    : [];
}

export function useRowMenu(name: string, items: readonly MenuItem[], id: string): ContextMenu {
  return useContextMenu(`Actions for ${name}`, [...items, ...useIdItems(id)]);
}
