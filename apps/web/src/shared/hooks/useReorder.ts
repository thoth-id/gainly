import { useRef, useState, type KeyboardEvent, type PointerEvent, type RefObject } from "react";
import { useAnnounce } from "../announce.tsx";
import { isDrag } from "../editLogic.ts";
import { clampIndex, indexAfterDrop, keyStep, movedText, positionText, slotAt, slotForIndex } from "../reorderLogic.ts";

interface Options {
  count: number;
  axis: "x" | "y";
  disabled: boolean;
  name: (index: number) => string;
  onMove: (from: number, to: number) => void;
  onActivate?: (index: number) => void;
}

interface Session {
  from: number;
  slot: number;
}

interface Point {
  x: number;
  y: number;
}

export interface GripProps {
  onPointerDown: (e: PointerEvent<HTMLButtonElement>) => void;
  onPointerMove: (e: PointerEvent<HTMLButtonElement>) => void;
  onPointerUp: (e: PointerEvent<HTMLButtonElement>) => void;
  onPointerCancel: () => void;
  onKeyDown: (e: KeyboardEvent<HTMLButtonElement>) => void;
  onBlur: () => void;
  "aria-pressed": boolean;
  disabled: boolean;
}

export interface ItemAttrs {
  "data-reorder-item": true;
  "data-drop"?: "before" | "after";
  "data-lifted"?: true;
}

export interface Reorder {
  listRef: RefObject<HTMLUListElement | null>;
  itemAttrs: (index: number) => ItemAttrs;
  gripProps: (index: number) => GripProps;
}

// Reorders a list by dragging a grip (pointer) or with the keyboard on the grip: Space picks
// the item up, arrows move it, Space or Enter drops it, Escape cancels. With `onActivate`, a
// short press or Enter (when nothing is picked up) activates the item instead. Items must carry
// `itemAttrs` and live directly in the `listRef` element.
export function useReorder({ count, axis, disabled, name, onMove, onActivate }: Options): Reorder {
  const listRef = useRef<HTMLUListElement>(null);
  const announce = useAnnounce();
  const [shown, setShown] = useState<Session | null>(null);
  const [shownPicked, setShownPicked] = useState(false);
  // Events can arrive faster than React re-renders, so handlers read the refs.
  const sessionRef = useRef<Session | null>(null);
  const pickedRef = useRef(false);
  const startRef = useRef<Point | null>(null);
  const draggedRef = useRef(false);

  const setSession = (next: Session | null): void => {
    sessionRef.current = next;
    setShown(next);
  };
  const setPicked = (next: boolean): void => {
    pickedRef.current = next;
    setShownPicked(next);
  };
  const end = (): void => {
    setSession(null);
    setPicked(false);
  };

  const commit = (from: number, slot: number): void => {
    const to = indexAfterDrop(from, slot);
    end();
    if (to === from) return;
    onMove(from, to);
    announce(movedText(name(from), to, count));
  };

  const slotFromPointer = (e: PointerEvent): number => {
    const items = listRef.current?.querySelectorAll<HTMLElement>(":scope > [data-reorder-item]") ?? [];
    const mids = [...items].map((el) => {
      const r = el.getBoundingClientRect();
      return axis === "x" ? r.left + r.width / 2 : r.top + r.height / 2;
    });
    return slotAt(mids, axis === "x" ? e.clientX : e.clientY);
  };

  const itemAttrs = (index: number): ItemAttrs => {
    const attrs: ItemAttrs = { "data-reorder-item": true };
    const session = shown;
    if (!session) return attrs;
    if (session.from === index) attrs["data-lifted"] = true;
    const noop = session.slot === session.from || session.slot === session.from + 1;
    if (!noop && session.slot === index) attrs["data-drop"] = "before";
    else if (!noop && session.slot === count && index === count - 1) attrs["data-drop"] = "after";
    return attrs;
  };

  const gripProps = (index: number): GripProps => ({
    disabled,
    "aria-pressed": shownPicked && shown?.from === index,
    onPointerDown: (e) => {
      if (disabled || e.button !== 0) return;
      e.currentTarget.setPointerCapture(e.pointerId);
      setPicked(false);
      startRef.current = { x: e.clientX, y: e.clientY };
      draggedRef.current = false;
      setSession({ from: index, slot: index });
    },
    onPointerMove: (e) => {
      const session = sessionRef.current;
      const picked = pickedRef.current;
      const start = startRef.current;
      if (!session || picked || session.from !== index) return;
      if (onActivate && !draggedRef.current) {
        if (!start || !isDrag(e.clientX - start.x, e.clientY - start.y)) return;
        draggedRef.current = true;
      }
      setSession({ from: index, slot: slotFromPointer(e) });
    },
    onPointerUp: (e) => {
      const session = sessionRef.current;
      const picked = pickedRef.current;
      if (!session || picked || session.from !== index) return;
      if (onActivate && !draggedRef.current) {
        end();
        onActivate(index);
        return;
      }
      commit(index, slotFromPointer(e));
    },
    onPointerCancel: () => {
      if (!pickedRef.current) end();
    },
    onKeyDown: (e) => {
      if (disabled) return;
      const session = sessionRef.current;
      const picked = pickedRef.current;
      if (e.key === " ") {
        e.preventDefault();
        if (!picked) {
          setPicked(true);
          setSession({ from: index, slot: index });
          announce(`${positionText(name(index), index, count)}, picked up. Arrow keys move it, Space drops it, Escape cancels.`);
        } else if (session) {
          commit(session.from, session.slot);
        }
      } else if (e.key === "Enter") {
        e.preventDefault();
        if (picked && session) commit(session.from, session.slot);
        else if (!picked && onActivate) onActivate(index);
      } else if (e.key === "Escape" && (picked || session)) {
        e.preventDefault();
        end();
        announce(`Move cancelled. ${positionText(name(index), index, count)}`);
      } else if (picked && session) {
        const step = keyStep(e.key);
        if (step === null) return;
        e.preventDefault();
        const target = clampIndex(indexAfterDrop(session.from, session.slot) + step, count);
        setSession({ from: session.from, slot: slotForIndex(session.from, target) });
        announce(positionText(name(session.from), target, count));
      }
    },
    onBlur: () => {
      if (pickedRef.current) end();
    },
  });

  return { listRef, itemAttrs, gripProps };
}
