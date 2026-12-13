import type { ReactNode } from "react";
import { useCore } from "../../core/core.tsx";
import { Meter } from "../../shared/ui/Meter.tsx";
import { PrivacyButton } from "./Privacy.tsx";
import { TalkToggle } from "./TalkToggle.tsx";
import { ChannelBadge } from "./TalkControls.tsx";

export function MicBlock(): ReactNode {
  const { state, meters } = useCore();
  const mic = state.channels.find((c) => c.kind === "mic");
  return (
    <section className="side-block" aria-label="Mic">
      <div className="row-between">
        <span className="side-title">Mic</span>
        {mic && <ChannelBadge state={state} channel={mic} align="end" />}
      </div>
      {mic && <Meter bus={meters} source={{ kind: "channel", id: mic.id }} className="side-meter" title="Mic level" />}
      <div className="g-group side-pair" role="group" aria-label="Mic controls">
        <TalkToggle />
        <PrivacyButton />
      </div>
    </section>
  );
}
