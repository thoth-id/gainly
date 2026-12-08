import { useId, useRef, type KeyboardEvent, type ReactNode } from "react";
import { ICON_LABELS, ICON_ORDER, type GlyphId, type Appearance, type IconId } from "@app/client";
import { Glyph } from "./IconMark.tsx";
import { ICON_MD } from "../sizes.ts";

interface Option {
  value: IconId | null;
  label: string;
  glyph: GlyphId;
}

interface AppearancePickerProps {
  value: Appearance;
  fallback: GlyphId;
  defaultIconLabel?: string;
  onChange: (appearance: Appearance) => void;
}

// One tab stop; arrows move and select, like native radios.
export function AppearancePicker({ value, fallback, defaultIconLabel = "Default icon", onChange }: AppearancePickerProps): ReactNode {
  const labelId = useId();
  const refs = useRef<(HTMLButtonElement | null)[]>([]);
  const options: Option[] = [
    { value: null, label: defaultIconLabel, glyph: fallback },
    ...ICON_ORDER.map((id) => ({ value: id, label: `${ICON_LABELS[id]} icon`, glyph: id })),
  ];
  const checked = Math.max(0, options.findIndex((o) => o.value === value.icon));

  const select = (icon: IconId | null): void => onChange({ ...value, icon });

  const move = (e: KeyboardEvent<HTMLDivElement>): void => {
    const step = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[e.key];
    let next: number;
    if (step !== undefined) next = (checked + step + options.length) % options.length;
    else if (e.key === "Home") next = 0;
    else if (e.key === "End") next = options.length - 1;
    else return;
    e.preventDefault();
    select(options[next]?.value ?? null);
    refs.current[next]?.focus();
  };

  return (
    <div className="picker-group">
      <span className="g-label" id={labelId}>
        Icon
      </span>
      <div role="radiogroup" aria-labelledby={labelId} className="icon-grid" onKeyDown={move}>
        {options.map((option, i) => (
          <button
            key={option.label}
            ref={(el) => {
              refs.current[i] = el;
            }}
            type="button"
            role="radio"
            aria-checked={i === checked}
            aria-label={option.label}
            title={option.label}
            tabIndex={i === checked ? 0 : -1}
            className="icon-cell"
            onClick={() => select(option.value)}
          >
            <Glyph glyph={option.glyph} size={ICON_MD} />
          </button>
        ))}
      </div>
    </div>
  );
}
