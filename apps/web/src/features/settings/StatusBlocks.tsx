import type { ReactNode } from "react";
import { connectionBadge } from "../../shared/connection.ts";
import { Badge } from "../../shared/ui/Badge.tsx";
import { DiagnosticsPanel } from "./DiagnosticsPanel.tsx";
import { useDevMode } from "../../shared/devMode.tsx";
import type { SidebarBlockProps } from "../types.ts";

export function ConnectionBlock({ status }: SidebarBlockProps): ReactNode {
  const badge = connectionBadge(status);
  return (
    <section className="side-block" aria-label="Core">
      <div className="row-between">
        <span className="side-title">Core</span>
        <Badge tone={badge.tone} dot>
          {badge.label}
        </Badge>
      </div>
    </section>
  );
}

export function DevDiagnostics(): ReactNode {
  const { enabled } = useDevMode();
  return enabled ? <DiagnosticsPanel /> : null;
}
