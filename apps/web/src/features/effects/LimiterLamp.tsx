import { useEffect, useRef, type ReactNode } from "react";
import { Badge } from "../../shared/ui/Badge.tsx";
import type { MeterBus } from "../../core/meterBus.ts";
import { isLimiting } from "./effectsLogic.ts";

const HOLD_MS = 400;

interface LimiterLampProps {
  bus: MeterBus;
  effectId: string;
}

/** Lights while the limiter of a gain effect is pulling the level down. Decorative like the meters: it is driven from the meter bus, not React state. */
export function LimiterLamp({ bus, effectId }: LimiterLampProps): ReactNode {
  const lamp = useRef<HTMLSpanElement>(null);
  useEffect(() => {
    let heldMs = 0;
    let lit = false;
    return bus.subscribe({ kind: "limiter", id: effectId }, (reductionDb, _unused, dt) => {
      heldMs = isLimiting(reductionDb) ? HOLD_MS : Math.max(0, heldMs - dt);
      const next = heldMs > 0;
      if (next === lit) return;
      lit = next;
      if (lamp.current) lamp.current.hidden = !next;
    });
  }, [bus, effectId]);
  return (
    <span ref={lamp} hidden aria-hidden="true">
      <Badge tone="warning" title="The limiter is holding the level at -1 dBFS. Lower the gain if it keeps acting">
        Limiting
      </Badge>
    </span>
  );
}
