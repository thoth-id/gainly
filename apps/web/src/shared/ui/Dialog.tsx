import { useEffect, useId, useRef, useState, type FormEvent, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { Button } from "./Button.tsx";
import { IconButton } from "./IconButton.tsx";

interface DialogProps {
  title: string;
  onClose: () => void;
  children: ReactNode;
  description?: string;
  footer?: ReactNode;
  flush?: boolean;
  size?: "sm" | "md" | "lg";
}

// Native modal dialog: it traps focus, closes on Escape and gives focus back to the opener.
export function Dialog({ title, onClose, children, description, footer, flush = false, size = "md" }: DialogProps): ReactNode {
  const ref = useRef<HTMLDialogElement>(null);
  const titleId = useId();
  const descId = useId();
  const [opener] = useState(() => document.activeElement);

  useEffect(() => {
    const el = ref.current;
    if (el && !el.open) {
      el.showModal();
      // The close button is first in the tab order, so the browser focuses it; an autofocus field, the first usable field or the first footer button is the better start.
      if (document.activeElement?.classList.contains("g-dialog-x")) {
        const fields = el.querySelectorAll<HTMLElement>(".dlg-body :is(input:not([type=file], [type=hidden]), select, textarea)");
        const field = [...fields].find((f) => !(f as HTMLInputElement).disabled && f.getClientRects().length > 0);
        (el.querySelector<HTMLElement>("[autofocus]") ?? field ?? el.querySelector<HTMLElement>(".g-dialog-foot button"))?.focus();
      }
    }
    // Removing the dialog from the DOM ends the modal state; focus goes back to the opener.
    return () => {
      queueMicrotask(() => {
        if (el && !el.isConnected && opener instanceof HTMLElement) opener.focus();
      });
    };
  }, [opener]);

  // In the body, so a dialog opened from a table row or header stays out of the table structure.
  return createPortal(
    <dialog
      ref={ref}
      className="g-dialog dlg"
      data-size={size}
      aria-labelledby={titleId}
      aria-describedby={description ? descId : undefined}
      onClose={onClose}
      onClick={(e) => {
        if (e.target === e.currentTarget) e.currentTarget.close();
      }}
    >
      <div className="g-dialog-head">
        <div className="dlg-titles">
          <h2 className="g-dialog-title" id={titleId}>
            {title}
          </h2>
          {description && (
            <p className="g-dialog-desc dlg-desc" id={descId}>
              {description}
            </p>
          )}
        </div>
        <IconButton icon="close" label="Close" variant="ghost" className="g-dialog-x" onClick={() => ref.current?.close()} />
      </div>
      <div className="g-dialog-body dlg-body" data-flush={flush}>
        {children}
      </div>
      {footer && <div className="g-dialog-foot">{footer}</div>}
    </dialog>,
    document.body,
  );
}

interface PromptDialogProps {
  title: string;
  label: string;
  initial?: string;
  submitLabel: string;
  onSubmit: (value: string) => void;
  onClose: () => void;
}

export function PromptDialog({ title, label, initial = "", submitLabel, onSubmit, onClose }: PromptDialogProps): ReactNode {
  const ref = useRef<HTMLInputElement>(null);
  const formId = useId();
  const inputId = useId();
  const submit = (e: FormEvent<HTMLFormElement>): void => {
    e.preventDefault();
    const value = ref.current?.value.trim() ?? "";
    if (!value) return;
    onSubmit(value);
    onClose();
  };
  return (
    <Dialog
      title={title}
      onClose={onClose}
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button type="submit" form={formId} variant="primary">
            {submitLabel}
          </Button>
        </>
      }
    >
      <form id={formId} onSubmit={submit} method="dialog" className="g-field">
        <label className="g-label" htmlFor={inputId}>
          {label}
        </label>
        <input id={inputId} ref={ref} className="g-input" autoFocus defaultValue={initial} onFocus={(e) => e.currentTarget.select()} />
      </form>
    </Dialog>
  );
}

interface ConfirmDialogProps {
  title: string;
  message: string;
  confirmLabel: string;
  onConfirm: () => void;
  onClose: () => void;
}

export function ConfirmDialog({ title, message, confirmLabel, onConfirm, onClose }: ConfirmDialogProps): ReactNode {
  return (
    <Dialog
      title={title}
      onClose={onClose}
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button
            variant="danger"
            onClick={() => {
              onConfirm();
              onClose();
            }}
          >
            {confirmLabel}
          </Button>
        </>
      }
    >
      <p>{message}</p>
    </Dialog>
  );
}
