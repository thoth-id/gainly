import { clamp01 } from "./levels.ts";

export const KNOB_SWEEP_DEG = 270;
const KNOB_START_DEG = -KNOB_SWEEP_DEG / 2;
// A full turn of the value takes this many pixels of vertical drag.
const DRAG_RANGE_PX = 160;
const FINE_FACTOR = 0.1;
const ARROW_STEP = 0.01;
const PAGE_STEP = 0.1;
const WHEEL_STEP = 0.02;

// 0 points to the lower left, 1 to the lower right, 0.5 straight up.
export function valueToAngle(value: number): number {
  return KNOB_START_DEG + clamp01(value) * KNOB_SWEEP_DEG;
}

function round2(value: number): number {
  return Math.round(value * 100) / 100;
}

// Dragging up (negative dy, in screen pixels) raises the value.
export function dragToValue(startValue: number, dy: number, fine: boolean): number {
  const scale = fine ? FINE_FACTOR : 1;
  return clamp01(round2(startValue - (dy / DRAG_RANGE_PX) * scale));
}

export function keyToValue(value: number, key: string): number | null {
  switch (key) {
    case "ArrowUp":
    case "ArrowRight":
      return clamp01(round2(value + ARROW_STEP));
    case "ArrowDown":
    case "ArrowLeft":
      return clamp01(round2(value - ARROW_STEP));
    case "PageUp":
      return clamp01(round2(value + PAGE_STEP));
    case "PageDown":
      return clamp01(round2(value - PAGE_STEP));
    case "Home":
      return 0;
    case "End":
      return 1;
    default:
      return null;
  }
}

// Wheel up (negative deltaY) raises the value.
export function wheelToValue(value: number, deltaY: number, fine: boolean): number {
  const step = WHEEL_STEP * (fine ? FINE_FACTOR : 1);
  return clamp01(round2(value + (deltaY < 0 ? step : -step)));
}

function point(cx: number, cy: number, r: number, deg: number): [number, number] {
  const rad = (deg * Math.PI) / 180;
  return [cx + r * Math.sin(rad), cy - r * Math.cos(rad)];
}

export function arcPath(cx: number, cy: number, r: number, fromDeg: number, toDeg: number): string {
  const [x1, y1] = point(cx, cy, r, fromDeg);
  const [x2, y2] = point(cx, cy, r, toDeg);
  const large = toDeg - fromDeg > 180 ? 1 : 0;
  return `M ${x1.toFixed(2)} ${y1.toFixed(2)} A ${r} ${r} 0 ${large} 1 ${x2.toFixed(2)} ${y2.toFixed(2)}`;
}
