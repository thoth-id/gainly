import { Icon, type IconName } from "./Icon.tsx";
import { useEffect, useId, useLayoutEffect, useRef, useState, type KeyboardEvent, type MouseEvent, type ReactNode, type RefObject } from "react";
import { createPortal } from "react-dom";
import { anchoredPosition, isContextKey, isTextEditable, pointerPosition, type Place, type Point, type Size } from "../menuLogic.ts";

export type MenuItem =
  | { kind?: "item"; label: string; icon?: IconName; /** Drawn instead of `icon`. */ mark?: ReactNode; /** Mono text on the right, such as a shortcut or "Dev". */ hint?: string; onSelect: () => void; disabled?: boolean; danger?: boolean; /** A checkable item: the menu announces it as a checkbox and draws a check while it is on. */ checked?: boolean }
  | { kind: "separator" }
  /** A label for the items that follow, up to the next separator or heading. They are grouped under it for assistive technology. */
  | { kind: "heading"; label: string; mark?: ReactNode };

interface MenuProps {
  label: string;
  items: readonly MenuItem[];
  icon?: IconName;
  disabled?: boolean;
  className?: string;
  tabIndex?: number;
}

export function Menu({ label, items, icon = "more_vert", disabled, className = "", tabIndex }: MenuProps): ReactNode {
  const [open, setOpen] = useState(false);
  const trigger = useRef<HTMLButtonElement>(null);

  const close = (returnFocus: boolean): void => {
    setOpen(false);
    if (returnFocus) trigger.current?.focus();
  };

  const onTriggerKeyDown = (e: KeyboardEvent<HTMLButtonElement>): void => {
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      setOpen(true);
    }
  };

  return (
    <>
      <button
        ref={trigger}
        type="button"
        className={`g-btn g-btn--ghost g-btn--md g-btn--icon ${className}`.trim()}
        aria-label={label}
        title={label}
        aria-haspopup="menu"
        aria-expanded={open}
        disabled={disabled}
        tabIndex={tabIndex}
        onClick={() => (open ? close(true) : setOpen(true))}
        onKeyDown={onTriggerKeyDown}
      >
        <Icon name={icon} />
      </button>
      {open && (
        <MenuPopup
          label={label}
          items={items}
          ignore={trigger}
          place={(size) => anchoredPosition(trigger.current?.getBoundingClientRect() ?? ZERO_BOX, size, viewport())}
          onClose={close}
        />
      )}
    </>
  );
}

const ZERO_BOX = { left: 0, top: 0, right: 0, bottom: 0 };

function viewport(): Size {
  return { width: window.innerWidth, height: window.innerHeight };
}

interface PopupProps {
  label: string;
  items: readonly MenuItem[];
  place: (size: Size) => Place;
  onClose: (returnFocus: boolean) => void;
  ignore?: RefObject<HTMLElement | null>;
}

type Entry = Extract<MenuItem, { onSelect: () => void }>;
type Heading = Extract<MenuItem, { kind: "heading" }>;
type Section = { kind: "separator" } | { kind: "items"; heading: Heading | null; items: Entry[] };

// Items after a heading, up to the next separator or heading, form one group.
function sections(items: readonly MenuItem[]): Section[] {
  const out: Section[] = [];
  let current: Extract<Section, { kind: "items" }> | null = null;
  for (const item of items) {
    if (item.kind === "separator") {
      out.push({ kind: "separator" });
      current = null;
    } else if (item.kind === "heading") {
      if (out.length > 0 && out[out.length - 1]?.kind !== "separator") out.push({ kind: "separator" });
      current = { kind: "items", heading: item, items: [] };
      out.push(current);
    } else {
      if (!current) {
        current = { kind: "items", heading: null, items: [] };
        out.push(current);
      }
      current.items.push(item);
    }
  }
  return out;
}

function renderItem(item: Entry, key: string, hasLead: boolean, onClose: (returnFocus: boolean) => void): ReactNode {
  return (
    <button
      key={key}
      type="button"
      role={item.checked === undefined ? "menuitem" : "menuitemcheckbox"}
      aria-checked={item.checked}
      tabIndex={-1}
      aria-disabled={item.disabled || undefined}
      className={`g-menu-item${item.danger ? " is-danger" : ""}`}
      onClick={() => {
        if (item.disabled) return;
        onClose(true);
        item.onSelect();
      }}
    >
      {item.mark ?? (item.icon ? <Icon name={item.icon} /> : hasLead && <span className="menu-lead" aria-hidden="true" />)}
      <span className="g-menu-text">{item.label}</span>
      {item.hint && <span className="g-menu-kbd">{item.hint}</span>}
      {item.checked !== undefined && (
        <span className="g-check-box" aria-hidden="true">
          <Icon name="check" size={12} className="g-check-mark" />
        </span>
      )}
    </button>
  );
}

function MenuPopup({ label, items, place, onClose, ignore }: PopupProps): ReactNode {
  const [pos, setPos] = useState<Place | null>(null);
  const menu = useRef<HTMLDivElement>(null);
  const menuId = useId();

  useLayoutEffect(() => {
    if (!menu.current) return;
    const m = menu.current.getBoundingClientRect();
    setPos(place({ width: m.width, height: m.height }));
  }, []);

  // Focus moves in only once the menu is placed: hidden elements cannot take focus.
  const placed = pos !== null;
  useEffect(() => {
    if (placed) menu.current?.querySelector<HTMLElement>("[role^=menuitem]")?.focus();
  }, [placed]);

  useEffect(() => {
    const onPointerDown = (e: PointerEvent): void => {
      const target = e.target as Node;
      if (menu.current?.contains(target) || ignore?.current?.contains(target)) return;
      onClose(false);
    };
    const onDismiss = (): void => onClose(false);
    document.addEventListener("pointerdown", onPointerDown);
    window.addEventListener("resize", onDismiss);
    window.addEventListener("scroll", onDismiss, true);
    return () => {
      document.removeEventListener("pointerdown", onPointerDown);
      window.removeEventListener("resize", onDismiss);
      window.removeEventListener("scroll", onDismiss, true);
    };
  }, [onClose, ignore]);

  const onMenuKeyDown = (e: KeyboardEvent<HTMLDivElement>): void => {
    const els = [...(menu.current?.querySelectorAll<HTMLElement>("[role^=menuitem]") ?? [])];
    const index = els.indexOf(document.activeElement as HTMLElement);
    const focus = (i: number): void => els[(i + els.length) % els.length]?.focus();
    switch (e.key) {
      case "ArrowDown":
        e.preventDefault();
        focus(index + 1);
        break;
      case "ArrowUp":
        e.preventDefault();
        focus(index - 1);
        break;
      case "Home":
        e.preventDefault();
        focus(0);
        break;
      case "End":
        e.preventDefault();
        focus(els.length - 1);
        break;
      case "Escape":
        e.preventDefault();
        e.stopPropagation();
        onClose(true);
        break;
      case "Tab":
        onClose(true);
        break;
    }
  };

  const hasLead = items.some((item) => item.kind !== "separator" && item.kind !== "heading" && (item.icon !== undefined || item.mark !== undefined));

  return createPortal(
    <div ref={menu} id={menuId} role="menu" aria-label={label} className="g-menu menu-pop" style={pos ?? { left: 0, top: 0, visibility: "hidden" }} onKeyDown={onMenuKeyDown}>
      {sections(items).map((section, i) =>
        section.kind === "separator" ? (
          <div key={i} role="separator" className="g-menu-sep" />
        ) : section.heading ? (
          <div key={i} role="group" aria-labelledby={`${menuId}-${i}`}>
            <div id={`${menuId}-${i}`} className="g-menu-label menu-label">
              {section.heading.mark}
              {section.heading.label}
            </div>
            {section.items.map((item, j) => renderItem(item, `${i}-${j}`, hasLead, onClose))}
          </div>
        ) : (
          section.items.map((item, j) => renderItem(item, `${i}-${j}`, hasLead, onClose))
        ),
      )}
    </div>,
    menuHost(),
  );
}

// A modal dialog hides the page behind it, so a menu opened inside one has to live inside it.
function menuHost(): HTMLElement {
  const modals = document.querySelectorAll<HTMLElement>("dialog:modal");
  return modals[modals.length - 1] ?? document.body;
}

export interface ContextMenu {
  props: { onContextMenu: (e: MouseEvent<HTMLElement>) => void; onKeyDown: (e: KeyboardEvent<HTMLElement>) => void };
  element: ReactNode;
}

interface Opened {
  point: Point;
  returnTo: Element | null;
}

export function useContextMenu(label: string, items: readonly MenuItem[]): ContextMenu {
  const [opened, setOpened] = useState<Opened | null>(null);
  const close = (returnFocus: boolean): void => {
    if (returnFocus && opened?.returnTo instanceof HTMLElement && opened.returnTo.isConnected) opened.returnTo.focus();
    setOpened(null);
  };
  // Events from the portaled menu bubble through React to the owner; only its own DOM counts.
  const own = (e: { currentTarget: Element; target: EventTarget }): boolean => e.currentTarget.contains(e.target as Node);
  const empty = items.length === 0;

  const props: ContextMenu["props"] = empty
    ? { onContextMenu: () => {}, onKeyDown: () => {} }
    : {
        onContextMenu: (e) => {
          if (!own(e) || isTextEditable(e.target as HTMLElement)) return;
          e.preventDefault();
          setOpened({ point: { x: e.clientX, y: e.clientY }, returnTo: document.activeElement });
        },
        onKeyDown: (e) => {
          if (!own(e) || !isContextKey(e.key, e.shiftKey) || isTextEditable(e.target as HTMLElement)) return;
          e.preventDefault();
          const box = (e.target as HTMLElement).getBoundingClientRect();
          setOpened({ point: { x: box.left, y: box.bottom }, returnTo: e.target as Element });
        },
      };

  const element =
    opened === null || empty ? null : (
      <MenuPopup label={label} items={items} place={(size) => pointerPosition(opened.point, size, viewport())} onClose={close} />
    );
  return { props, element };
}
