export type KeySpec =
  | { kind: "key"; key: string; shift?: boolean | "any" }
  | { kind: "digit"; shift: boolean; n?: number }
  | { kind: "fkey" };

export interface ShortcutDef {
  id: string;
  scope: string;
  spec: KeySpec;
  keys: readonly string[];
  description: string;
}

export interface KeyEventLike {
  key: string;
  code: string;
  shiftKey: boolean;
  ctrlKey: boolean;
  metaKey: boolean;
  altKey: boolean;
  isComposing?: boolean;
  target: unknown;
}

interface TargetLike {
  tagName?: string;
  type?: string;
  isContentEditable?: boolean;
}

// Inputs that do not take typed characters keep the shortcuts working (sliders, checkboxes).
const NON_TEXT_INPUTS = new Set(["range", "checkbox", "radio", "button", "submit", "reset", "color", "file", "image"]);

export function isTypingTarget(target: unknown): boolean {
  if (typeof target !== "object" || target === null) return false;
  const t = target as TargetLike;
  if (t.isContentEditable) return true;
  const tag = t.tagName?.toUpperCase();
  if (tag === "TEXTAREA" || tag === "SELECT") return true;
  if (tag === "INPUT") return !NON_TEXT_INPUTS.has((t.type ?? "text").toLowerCase());
  return false;
}

// Combos with Ctrl, Cmd or Alt belong to the browser and the OS.
export function canHandleKey(e: KeyEventLike): boolean {
  if (e.isComposing || e.ctrlKey || e.metaKey || e.altKey) return false;
  return !isTypingTarget(e.target);
}

// Returns 1..9 for Digit1..Digit9 (by physical key, so Shift+1 works on any layout).
export function digitOf(e: Pick<KeyEventLike, "code">): number | null {
  const m = /^Digit([1-9])$/.exec(e.code);
  return m?.[1] ? Number(m[1]) : null;
}

export function fkeyOf(e: Pick<KeyEventLike, "key">): number | null {
  const m = /^F([1-9])$/.exec(e.key);
  return m?.[1] ? Number(m[1]) : null;
}

export function slotOf(e: Pick<KeyEventLike, "key" | "code">): number | null {
  return digitOf(e) ?? fkeyOf(e);
}

function matchesSpec(e: KeyEventLike, spec: KeySpec): boolean {
  if (spec.kind === "fkey") return fkeyOf(e) !== null && !e.shiftKey;
  if (spec.kind === "digit") return digitOf(e) !== null && e.shiftKey === spec.shift && (spec.n === undefined || digitOf(e) === spec.n);
  if (spec.shift !== "any" && e.shiftKey !== (spec.shift ?? false)) return false;
  return e.key.toLowerCase() === spec.key;
}

export function findShortcut(e: KeyEventLike, defs: readonly ShortcutDef[]): ShortcutDef | null {
  if (!canHandleKey(e)) return null;
  return defs.find((d) => matchesSpec(e, d.spec)) ?? null;
}

// Value for aria-keyshortcuts: ranges such as "1-9" expand to one alternative per key.
export function shortcutAttr(def: Pick<ShortcutDef, "keys">): string {
  const last = def.keys[def.keys.length - 1] ?? "";
  const range = /^(F?)(\d)-F?(\d)$/.exec(last);
  if (!range) return def.keys.join("+");
  const prefix = def.keys.slice(0, -1);
  const out: string[] = [];
  for (let n = Number(range[2]); n <= Number(range[3]); n++) out.push([...prefix, `${range[1]}${n}`].join("+"));
  return out.join(" ");
}
