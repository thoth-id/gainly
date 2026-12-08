import type { ReactNode } from "react";
import { useAnnounce } from "../../shared/announce.tsx";
import { useCore } from "../../core/core.tsx";
import { MIX_META } from "../../shared/mixMeta.ts";
import type { MixId, State } from "@app/client";
import { isPushToTalk, pushToTalkAnnouncement, pushToTalkCommand, pushToTalkTitle, talkBadge, talkBadgeTitle, talkStatus } from "./talkLogic.ts";
import { Badge } from "../../shared/ui/Badge.tsx";
import { Toggle } from "../../shared/ui/Toggle.tsx";

/** Push-to-talk in one mix (ADR-0030): the mic is silent there unless a Talk key opens it. Sits in the Mic row, under that mix's send. */
export function PushToTalk({ state, mix }: { state: State; mix: MixId }): ReactNode {
  const { online, send } = useCore();
  const announce = useAnnounce();
  const on = isPushToTalk(state.talk, mix);
  const label = MIX_META[mix].label;
  return (
    <Toggle
      icon="mic"
      pressed={on}
      disabled={!online}
      data-mix={mix}
      aria-label={`Push to talk in ${label}`}
      title={pushToTalkTitle(label, on)}
      onChange={() => {
        void send(pushToTalkCommand(state.talk, mix));
        announce(pushToTalkAnnouncement(label, !on));
      }}
    >
      Push to talk
    </Toggle>
  );
}

/** The status of the Talk keys: on air, or speech that nobody hears. The live region stays in place while it is empty. */
export function TalkStatus({ state }: { state: State }): ReactNode {
  const status = talkStatus(state.talk);
  return (
    <span role="status" data-talk={status}>
      {status !== "idle" && (
        <Badge tone={status === "onAir" ? "success" : "danger"} dot title={talkBadgeTitle(status)}>
          {talkBadge(status)}
        </Badge>
      )}
    </span>
  );
}
