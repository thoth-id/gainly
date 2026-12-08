import type { ReactNode } from "react";
import { cx } from "./cx.ts";

export type Tone = "neutral" | "success" | "warning" | "danger" | "info";

interface BadgeProps {
  tone?: Tone;
  dot?: boolean;
  title?: string;
  className?: string;
  children: ReactNode;
}

export function Badge({ tone = "neutral", dot = false, title, className, children }: BadgeProps): ReactNode {
  return (
    <span className={cx("g-badge", `g-badge--${tone}`, className)} title={title}>
      {dot && <span className="g-badge-dot" aria-hidden="true" />}
      {children}
    </span>
  );
}
