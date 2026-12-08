import type { ReactNode } from "react";
import { useCore } from "../core/core.tsx";
import { registry, type ViewId } from "../features/index.ts";
import { PageHeader } from "../shared/ui/PageHeader.tsx";

export function ViewHeader({ view }: { view: ViewId }): ReactNode {
  const { state } = useCore();
  const def = registry.views.find((v) => v.id === view);
  if (!def) return null;
  const Actions = def.actions;
  return <PageHeader title={def.label} description={def.description(state)} actions={Actions && <Actions />} />;
}
