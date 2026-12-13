import type { ReactNode } from "react";
import { CAPTURE_LABEL, type CaptureState } from "../captureLogic.ts";
import { Badge } from "./Badge.tsx";
import { BadgeSlot } from "./BadgeSlot.tsx";

interface CaptureBadgeProps {
  state: CaptureState;
  title: string;
}

const CAPTURE_LABELS = Object.values(CAPTURE_LABEL);

export function CaptureBadge({ state, title }: CaptureBadgeProps): ReactNode {
  return (
    <BadgeSlot labels={CAPTURE_LABELS}>
      <Badge tone={state === "live" ? "success" : "neutral"} dot={state === "live"} title={title}>
        {CAPTURE_LABEL[state]}
      </Badge>
    </BadgeSlot>
  );
}
