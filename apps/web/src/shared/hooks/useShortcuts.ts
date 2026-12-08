import { useEffect } from "react";
import { registry, type ShortcutId } from "../../features/index.ts";
import { findShortcut, slotOf } from "../shortcuts.ts";

/** Returning false means the handler did nothing, so the key keeps its browser default. */
type Handler = (digit: number | null) => boolean | void;

const handlers = new Map<string, Handler>();

// Handlers exist only while the component that owns them is mounted, so each view
// registers its own shortcuts and the others stay inert.
export function useShortcut(id: ShortcutId, handler: Handler): void {
  useEffect(() => {
    handlers.set(id, handler);
    return () => {
      if (handlers.get(id) === handler) handlers.delete(id);
    };
  });
}

export function useShortcutListener(): void {
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent): void => {
      if (e.defaultPrevented || e.repeat) return;
      if (document.querySelector("dialog[open]")) return;
      if (e.target instanceof Element && e.target.closest("[role=menu]")) return;
      const def = findShortcut(e, registry.shortcuts);
      const handler = def ? handlers.get(def.id) : undefined;
      if (!handler) return;
      if (handler(slotOf(e)) === false) return;
      e.preventDefault();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);
}
