import type { ReactNode } from "react";
import { Badge } from "./Badge.tsx";

interface BadgeSlotProps {
  /** Every label the slot can show: it is as wide as the widest, so a change of state never moves what is next to it. */
  labels: readonly string[];
  /** Which side the badge sits on inside the slot; `end` for a slot at the end of a line. */
  align?: "start" | "end";
  children?: ReactNode;
}

export function BadgeSlot({ labels, align = "start", children }: BadgeSlotProps): ReactNode {
  return (
    <span className="badge-slot" data-align={align}>
      {labels.map((label) => (
        <Badge key={label} dot className="badge-ghost">
          {label}
        </Badge>
      ))}
      {children}
    </span>
  );
}
