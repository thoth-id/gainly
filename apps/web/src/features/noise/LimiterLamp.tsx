import { useEffect, useRef, type ReactNode } from "react";
import { Badge } from "../../shared/ui/Badge.tsx";
import type { MeterBus } from "../../core/meterBus.ts";
import { isLimiting } from "./micGainLogic.ts";

const HOLD_MS = 400;

/** Lights while the mic limiter is pulling the level down. Decorative like the meters: it is driven from the meter bus, not React state. */
export function LimiterLamp({ bus }: { bus: MeterBus }): ReactNode {
  const lamp = useRef<HTMLSpanElement>(null);
  useEffect(() => {
    let heldMs = 0;
    let lit = false;
    return bus.subscribe({ kind: "limiter" }, (reductionDb, _unused, dt) => {
      heldMs = isLimiting(reductionDb) ? HOLD_MS : Math.max(0, heldMs - dt);
      const next = heldMs > 0;
      if (next === lit) return;
      lit = next;
      if (lamp.current) lamp.current.hidden = !next;
    });
  }, [bus]);
  return (
    <span ref={lamp} hidden aria-hidden="true">
      <Badge tone="warning" title="The limiter is holding the mic at -1 dBFS. Lower the mic gain if it keeps acting">
        Limiting
      </Badge>
    </span>
  );
}
