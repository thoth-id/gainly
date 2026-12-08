export interface Point {
  x: number;
  y: number;
}

export interface Size {
  width: number;
  height: number;
}

export interface Box {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

export interface Place {
  left: number;
  top: number;
}

const MENU_MARGIN = 8;
const GAP = 4;

// Under the trigger and right-aligned with it; above it when there is no room below.
export function anchoredPosition(anchor: Box, menu: Size, viewport: Size, margin: number = MENU_MARGIN): Place {
  const left = Math.max(margin, Math.min(anchor.right - menu.width, viewport.width - menu.width - margin));
  const below = anchor.bottom + GAP;
  const top = below + menu.height > viewport.height - margin ? Math.max(margin, anchor.top - menu.height - GAP) : below;
  return { left, top };
}

// At the pointer, pushed back inside the viewport.
export function pointerPosition(point: Point, menu: Size, viewport: Size, margin: number = MENU_MARGIN): Place {
  return {
    left: Math.max(margin, Math.min(point.x, viewport.width - menu.width - margin)),
    top: Math.max(margin, Math.min(point.y, viewport.height - menu.height - margin)),
  };
}

export function isContextKey(key: string, shiftKey: boolean): boolean {
  return key === "ContextMenu" || (key === "F10" && shiftKey);
}

const TEXT_INPUT_TYPES = new Set(["", "text", "search", "url", "tel", "email", "password", "number"]);

interface ElementFacts {
  tagName: string;
  type?: string;
  isContentEditable: boolean;
}

// Where the browser's own menu stays, so copy and paste keep working.
export function isTextEditable({ tagName, type, isContentEditable }: ElementFacts): boolean {
  if (isContentEditable) return true;
  const tag = tagName.toLowerCase();
  if (tag === "textarea") return true;
  return tag === "input" && TEXT_INPUT_TYPES.has((type ?? "").toLowerCase());
}
