import type { IconName } from "@app/client";
import type { MenuItem } from "./ui/Menu.tsx";

// Slots sit between items: slot 0 is before the first item, slot `count` after the last.

export function slotAt(mids: readonly number[], pointer: number): number {
  return mids.filter((mid) => mid < pointer).length;
}

export function indexAfterDrop(from: number, slot: number): number {
  return slot > from ? slot - 1 : slot;
}

export function slotForIndex(from: number, index: number): number {
  return index > from ? index + 1 : index;
}

export function clampIndex(index: number, count: number): number {
  return Math.min(count - 1, Math.max(0, index));
}

export function keyStep(key: string): number | null {
  if (key === "ArrowUp" || key === "ArrowLeft") return -1;
  if (key === "ArrowDown" || key === "ArrowRight") return 1;
  return null;
}

export function positionText(name: string, index: number, count: number): string {
  return `${name}, position ${index + 1} of ${count}`;
}

export function movedText(name: string, index: number, count: number): string {
  return `${name} moved to position ${index + 1} of ${count}`;
}

type MoveStyle = "list" | "grid" | "stack";

const MOVE_ITEMS: Record<MoveStyle, { first: [string, IconName]; second: [string, IconName] }> = {
  list: { first: ["Move earlier", "arrow_upward"], second: ["Move later", "arrow_downward"] },
  grid: { first: ["Move earlier", "arrow_back"], second: ["Move later", "arrow_forward"] },
  stack: { first: ["Move up", "arrow_upward"], second: ["Move down", "arrow_downward"] },
};

export function reorderMenuItems(first: number | null, second: number | null, onMove: (index: number) => void, style: MoveStyle = "list"): MenuItem[] {
  const { first: a, second: b } = MOVE_ITEMS[style];
  return [
    { label: a[0], icon: a[1], disabled: first === null, onSelect: () => first !== null && onMove(first) },
    { label: b[0], icon: b[1], disabled: second === null, onSelect: () => second !== null && onMove(second) },
  ];
}
