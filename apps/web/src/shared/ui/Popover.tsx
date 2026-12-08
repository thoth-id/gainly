import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import { cx } from "./cx.ts";

interface TriggerProps {
  open: boolean;
  toggle: () => void;
  "aria-expanded": boolean;
  "aria-controls": string;
  "aria-haspopup": "dialog";
}

interface PopoverProps {
  label: string;
  trigger: (props: TriggerProps) => ReactNode;
  align?: "start" | "end";
  className?: string;
  children: ReactNode;
}

const FOCUSABLE = "a[href], button:not(:disabled), input:not(:disabled), select:not(:disabled), textarea:not(:disabled), [tabindex]:not([tabindex=\"-1\"])";

export function Popover({ label, trigger, align = "start", className, children }: PopoverProps): ReactNode {
  const [open, setOpen] = useState(false);
  const wrap = useRef<HTMLDivElement>(null);
  const panel = useRef<HTMLDivElement>(null);
  const panelId = useId();

  const close = (): void => {
    setOpen(false);
    wrap.current?.querySelector<HTMLElement>(":scope > :first-child")?.focus();
  };

  useEffect(() => {
    if (!open) return;
    const onPointerDown = (e: PointerEvent): void => {
      if (e.target instanceof Node && !wrap.current?.contains(e.target)) setOpen(false);
    };
    document.addEventListener("pointerdown", onPointerDown);
    return () => document.removeEventListener("pointerdown", onPointerDown);
  }, [open]);

  useEffect(() => {
    if (open) panel.current?.querySelector<HTMLElement>(FOCUSABLE)?.focus();
  }, [open]);

  return (
    <div
      ref={wrap}
      className="g-pop-wrap g-inline"
      onBlur={(e) => {
        if (open && e.relatedTarget instanceof Node && !wrap.current?.contains(e.relatedTarget)) setOpen(false);
      }}
      onKeyDown={(e) => {
        if (e.key !== "Escape" || !open) return;
        e.stopPropagation();
        close();
      }}
    >
      {trigger({
        open,
        toggle: () => setOpen((v) => !v),
        "aria-expanded": open,
        "aria-controls": panelId,
        "aria-haspopup": "dialog",
      })}
      {open && (
        <div ref={panel} id={panelId} role="dialog" aria-label={label} className={cx("g-pop", "g-popover", align === "end" && "is-end", className)}>
          {children}
        </div>
      )}
    </div>
  );
}
