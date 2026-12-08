import { useEffect, useRef, useState } from "react";
import { rateLimit, type RateLimited } from "../levels.ts";

const SEND_INTERVAL_MS = 33;
const SETTLE_MS = 400;

interface LiveValue {
  shown: number;
  change: (value: number) => void;
  settle: () => void;
}

// While the user drags, the local value shows at once and the commands are rate limited.
// After the gesture ends the core's value takes over again.
export function useLiveValue(value: number, onChange: (value: number) => void): LiveValue {
  const [local, setLocal] = useState<number | null>(null);
  const active = useRef(false);
  const settleTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const onChangeRef = useRef(onChange);
  onChangeRef.current = onChange;
  const limiter = useRef<RateLimited<number> | null>(null);

  useEffect(() => {
    const rl = rateLimit<number>(SEND_INTERVAL_MS, (v) => onChangeRef.current(v));
    limiter.current = rl;
    return () => {
      rl.cancel();
      if (settleTimer.current) clearTimeout(settleTimer.current);
    };
  }, []);

  useEffect(() => {
    if (!active.current) setLocal(null);
  }, [value]);

  const change = (v: number): void => {
    if (settleTimer.current) clearTimeout(settleTimer.current);
    active.current = true;
    setLocal(v);
    limiter.current?.push(v);
  };

  const settle = (): void => {
    if (!active.current) return;
    limiter.current?.flush();
    active.current = false;
    settleTimer.current = setTimeout(() => setLocal(null), SETTLE_MS);
  };

  return { shown: local ?? value, change, settle };
}
