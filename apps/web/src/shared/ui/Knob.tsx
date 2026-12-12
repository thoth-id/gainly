import { useEffect, useRef, type PointerEvent, type ReactNode } from "react";
import { volumePercent, volumeText } from "@app/client";
import { KNOB_SWEEP_DEG, arcPath, dragToValue, keyToValue, valueToAngle, wheelToValue } from "../knobLogic.ts";
import { useLiveValue } from "../hooks/useLiveValue.ts";

interface KnobProps {
  label: string;
  value: number;
  muted: boolean;
  disabled: boolean;
  onChange: (value: number) => void;
  showValue?: boolean;
  valueText?: (value: number) => string;
}

const CENTER = 24;
const RADIUS = 17;
const POINTER_FROM = 5;
const POINTER_TO = 14;
const START_DEG = -KNOB_SWEEP_DEG / 2;
const TRACK = arcPath(CENTER, CENTER, RADIUS, START_DEG, -START_DEG);

// A Grid knob: a square body, an arc that fills with the level and an indicator line. A div with role=slider
// (not a range input) because a native range cannot be drawn as a dial. Drag up or down, arrows, Page Up/Down, Home/End; the wheel
// works only while the knob has focus, so scrolling the page over it never changes a level.
export function Knob({ label, value, muted, disabled, onChange, showValue = false, valueText }: KnobProps): ReactNode {
  const { shown, change, settle } = useLiveValue(value, onChange);
  const ref = useRef<HTMLDivElement>(null);
  const drag = useRef<{ y: number; value: number } | null>(null);
  const shownRef = useRef(shown);
  shownRef.current = shown;
  const changeRef = useRef(change);
  changeRef.current = change;
  const settleRef = useRef(settle);
  settleRef.current = settle;

  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const onWheel = (e: WheelEvent): void => {
      if (document.activeElement !== el || el.getAttribute("aria-disabled") === "true") return;
      e.preventDefault();
      changeRef.current(wheelToValue(shownRef.current, e.deltaY, e.shiftKey));
      settleRef.current();
    };
    el.addEventListener("wheel", onWheel, { passive: false });
    return () => el.removeEventListener("wheel", onWheel);
  }, []);

  const onPointerDown = (e: PointerEvent<HTMLDivElement>): void => {
    if (disabled || e.button !== 0) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    e.currentTarget.focus();
    drag.current = { y: e.clientY, value: shown };
  };
  const onPointerMove = (e: PointerEvent<HTMLDivElement>): void => {
    const start = drag.current;
    if (start) change(dragToValue(start.value, e.clientY - start.y, e.shiftKey));
  };
  const endDrag = (): void => {
    if (!drag.current) return;
    drag.current = null;
    settle();
  };

  const angle = valueToAngle(shown);
  return (
    <>
      <div
        ref={ref}
        className="knob"
        role="slider"
        tabIndex={disabled ? -1 : 0}
        aria-label={label}
        aria-valuemin={0}
        aria-valuemax={1}
        aria-valuenow={shown}
        aria-valuetext={valueText ? valueText(shown) : volumeText(shown, muted)}
        aria-disabled={disabled}
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={endDrag}
        onPointerCancel={endDrag}
        onKeyDown={(e) => {
          if (disabled || e.ctrlKey || e.metaKey || e.altKey) return;
          const next = keyToValue(shown, e.key);
          if (next === null) return;
          e.preventDefault();
          change(next);
        }}
        onKeyUp={settle}
        onBlur={settle}
      >
        <svg className="knob-dial" viewBox="0 0 48 48" aria-hidden="true">
          <rect className="knob-body" x={0.5} y={0.5} width={47} height={47} />
          <path className="knob-track" d={TRACK} />
          {shown > 0 && <path className="knob-value" d={arcPath(CENTER, CENTER, RADIUS, START_DEG, angle)} />}
          <line
            className="knob-pointer"
            x1={CENTER}
            y1={CENTER - POINTER_FROM}
            x2={CENTER}
            y2={CENTER - POINTER_TO}
            transform={`rotate(${angle} ${CENTER} ${CENTER})`}
          />
        </svg>
      </div>
      {showValue && <output className="caption">{volumePercent(shown)}%</output>}
    </>
  );
}
