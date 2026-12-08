import type { ReactNode } from "react";
import { CAPTURE_LABEL, type CaptureState } from "../captureLogic.ts";
import { Badge } from "./Badge.tsx";

interface CaptureBadgeProps {
  state: CaptureState;
  title: string;
}

export function CaptureBadge({ state, title }: CaptureBadgeProps): ReactNode {
  return (
    <Badge tone={state === "live" ? "success" : "neutral"} dot={state === "live"} title={title}>
      {CAPTURE_LABEL[state]}
    </Badge>
  );
}
