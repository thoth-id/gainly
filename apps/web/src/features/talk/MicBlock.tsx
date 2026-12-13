import type { ReactNode } from "react";
import { useCore } from "../../core/core.tsx";
import { isOnAir, micBadge } from "./talkLogic.ts";
import { Meter } from "../../shared/ui/Meter.tsx";
import { PrivacyButton } from "./Privacy.tsx";
import { TalkToggle } from "./TalkToggle.tsx";
import { Badge } from "../../shared/ui/Badge.tsx";

export function MicBlock(): ReactNode {
  const { state, meters } = useCore();
  const mic = state.channels.find((c) => c.kind === "mic");
  const badge = micBadge(state.mic, state.talk, mic !== undefined && isOnAir(state, mic.id));
  return (
    <section className="side-block" aria-label="Mic">
      <div className="row-between">
        <span className="side-title">Mic</span>
        <Badge tone={badge.tone} dot={badge.dot}>
          {badge.label}
        </Badge>
      </div>
      {mic && <Meter bus={meters} source={{ kind: "channel", id: mic.id }} className="side-meter" title="Mic level" />}
      <div className="g-group side-pair" role="group" aria-label="Mic controls">
        <TalkToggle />
        <PrivacyButton />
      </div>
    </section>
  );
}
