import { useId, type ReactNode } from "react";
import { cx } from "./cx.ts";

interface SegmentItem<T extends string> {
  value: T;
  label: string;
}

interface SegmentedControlProps<T extends string> {
  label: string;
  items: readonly SegmentItem<T>[];
  value: T;
  onChange: (value: T) => void;
  className?: string;
  disabled?: boolean;
  title?: string;
  "aria-keyshortcuts"?: string;
}

// Native radios, so arrows, Tab and screen readers work without extra code. Styled with Grid's g-seg classes.
export function SegmentedControl<T extends string>({ label, items, value, onChange, className, disabled, title, "aria-keyshortcuts": keyshortcuts }: SegmentedControlProps<T>): ReactNode {
  const name = useId();
  return (
    <div role="radiogroup" aria-label={label} aria-keyshortcuts={keyshortcuts} title={title} className={cx("g-seg", className)}>
      {items.map((item) => (
        <label key={item.value} className="g-seg-item">
          <input
            type="radio"
            className="g-seg-input"
            name={name}
            value={item.value}
            checked={item.value === value}
            disabled={disabled}
            onChange={() => onChange(item.value)}
          />
          {item.label}
        </label>
      ))}
    </div>
  );
}
