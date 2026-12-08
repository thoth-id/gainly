import type { ReactNode } from "react";
import { useCore } from "../../core/core.tsx";
import { diagnosticFacts, stateJson } from "../../shared/devMode.ts";
import { useDevMode } from "../../shared/devMode.tsx";
import { Button } from "../../shared/ui/Button.tsx";

/** Shown only in dev mode, below the current view. */
export function DiagnosticsPanel(): ReactNode {
  const { state } = useCore();
  const { copy } = useDevMode();
  return (
    <section className="dx" aria-labelledby="diagnostics-h">
      <div className="dx-head">
        <h2 className="g-h3" id="diagnostics-h">
          Diagnostics
        </h2>
        <Button size="sm" icon="content_copy" onClick={() => copy(stateJson(state), "Copied state JSON")}>
          Copy state JSON
        </Button>
      </div>
      <dl>
        {diagnosticFacts(state, window.location.origin).map(([label, value]) => (
          <div key={label} className="dx-fact">
            <dt>{label}</dt>
            <dd>{value}</dd>
          </div>
        ))}
      </dl>
    </section>
  );
}
