import type { ReactNode } from "react";
import { useAnnounce } from "../../shared/announce.tsx";
import { useCore } from "../../core/core.tsx";
import { LISTEN_OPTIONS, listenAnnouncement, listenBadge, listenLabel, listenTitle } from "./listenLogic.ts";
import type { Listen, State } from "@app/client";
import { shortcutAttr } from "../index.ts";
import { Badge } from "../../shared/ui/Badge.tsx";
import { SegmentedControl } from "../../shared/ui/SegmentedControl.tsx";

const ITEMS = LISTEN_OPTIONS.map((value) => ({ value, label: listenLabel(value) }));

// What the personal output plays (ADR-0020). A badge reminds the user while the headphones do not play Personal.
export function ListenTo({ state }: { state: State }): ReactNode {
  const { online, send } = useCore();
  const announce = useAnnounce();
  const badge = listenBadge(state.listen);
  return (
    <>
      <h3 className="g-h3">Listening to</h3>
      <SegmentedControl<Listen>
        label="Listening to"
        title={`${listenTitle(state.listen)} (L cycles)`}
        aria-keyshortcuts={shortcutAttr("cycleListen")}
        items={ITEMS}
        value={state.listen}
        disabled={!online}
        onChange={(listen) => {
          void send({ type: "setListen", listen });
          announce(listenAnnouncement(listen));
        }}
      />
      {badge ? (
        <div>
          <Badge tone="info" title={listenTitle(state.listen)}>
            {badge}
          </Badge>
        </div>
      ) : (
        <span className="mx-caption">{listenTitle(state.listen)}.</span>
      )}
    </>
  );
}
