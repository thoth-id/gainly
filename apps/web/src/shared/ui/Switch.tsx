import { useId, type ReactNode } from "react";
import { cx } from "./cx.ts";

interface SwitchProps {
  label: string;
  checked: boolean;
  onChange: (checked: boolean) => void;
  disabled?: boolean;
  className?: string;
}

export function Switch({ label, checked, onChange, disabled, className }: SwitchProps): ReactNode {
  const id = useId();
  return (
    <div className={cx("g-switch-row", disabled && "is-disabled", className)}>
      <button
        type="button"
        role="switch"
        id={id}
        className="g-switch"
        aria-checked={checked}
        disabled={disabled}
        onClick={() => onChange(!checked)}
      >
        <span className="g-switch-thumb" />
      </button>
      <label htmlFor={id} className="g-check-label">
        {label}
      </label>
    </div>
  );
}
