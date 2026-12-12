import type { CSSProperties, ReactNode } from "react";
import { volumeText } from "@app/client";
import { useLiveValue } from "../hooks/useLiveValue.ts";

type FaderStyle = CSSProperties & { "--p": number };

interface FaderProps {
  label: string;
  value: number;
  muted: boolean;
  disabled: boolean;
  vertical: boolean;
  onChange: (value: number) => void;
  valueText?: (value: number) => string;
}

// A native range input: it brings arrows, Page Up/Down, Home/End and touch for free. The square cap and the
// filled track are styled in controls.css; the value is spoken in percent (format.ts).
export function Fader({ label, value, muted, disabled, vertical, onChange, valueText }: FaderProps): ReactNode {
  const { shown, change, settle } = useLiveValue(value, onChange);
  const style: FaderStyle = { "--p": shown };
  return (
    <input
      type="range"
      className="fader"
      min={0}
      max={1}
      step={0.01}
      value={shown}
      disabled={disabled}
      aria-label={label}
      aria-orientation={vertical ? "vertical" : "horizontal"}
      aria-valuetext={valueText ? valueText(shown) : volumeText(shown, muted)}
      style={style}
      onChange={(e) => change(Number(e.target.value))}
      onPointerUp={settle}
      onKeyUp={settle}
      onBlur={settle}
    />
  );
}
