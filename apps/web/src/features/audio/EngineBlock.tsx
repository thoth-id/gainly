import type { ReactNode } from "react";
import { useCore } from "../../core/core.tsx";
import { connectionBadge } from "../../shared/connection.ts";
import { engineBadge, engineFacts } from "./engineLogic.ts";
import { Badge } from "../../shared/ui/Badge.tsx";
import type { SidebarBlockProps } from "../types.ts";

export function EngineBlock({ status }: SidebarBlockProps): ReactNode {
  const { engine } = useCore().state;
  const badge = engineBadge(engine);
  const connection = connectionBadge(status);
  return (
    <section className="side-block" aria-label="Engine">
      <div className="row-between">
        <span className="side-title">Engine</span>
        <Badge tone={badge.tone}>{badge.label}</Badge>
      </div>
      {engineFacts(engine).map((fact) => (
        <span key={fact} className="caption side-fact">
          {fact}
        </span>
      ))}
      <div className="row-between">
        <span className="caption side-fact">Core</span>
        <Badge tone={connection.tone} dot>
          {connection.label}
        </Badge>
      </div>
    </section>
  );
}
