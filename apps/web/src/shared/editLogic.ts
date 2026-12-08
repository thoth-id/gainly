import type { Appearance } from "@app/client";

// Same limit as the core's `checked_name`.
export const MAX_NAME = 64;

// A press that stays within this distance (px) before release is a click, not a drag.
const DRAG_THRESHOLD = 4;

export function isDrag(dx: number, dy: number): boolean {
  return Math.hypot(dx, dy) >= DRAG_THRESHOLD;
}

export function nameProblem(name: string): string | null {
  const trimmed = name.trim();
  if (trimmed === "") return "Enter a name.";
  if ([...trimmed].length > MAX_NAME) return `Use at most ${MAX_NAME} characters.`;
  return null;
}

interface EditValue {
  name: string;
  appearance: Appearance;
}

export interface EditChanges {
  name: string | null;
  appearance: Appearance | null;
}

// What Save has to send: only the parts that differ. Mixes have no rename command. Only the icon is editable, so a new
// appearance carries the stored color over unchanged.
export function editChanges(initial: EditValue, draft: EditValue, nameEditable: boolean): EditChanges {
  const name = draft.name.trim();
  return {
    name: nameEditable && name !== initial.name ? name : null,
    appearance: draft.appearance.icon !== initial.appearance.icon ? { icon: draft.appearance.icon, color: initial.appearance.color } : null,
  };
}
