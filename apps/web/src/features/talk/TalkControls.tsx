import type { ReactNode } from "react";
import type { Channel, State } from "@app/client";
import { hasPushToTalk, isOnAir, onAirAnnouncement, talkBadge, talkBadgeTitle, talkStatus } from "./talkLogic.ts";
import { Badge } from "../../shared/ui/Badge.tsx";

/** The status of the Talk keys in the Mic row: the Mic on air, or speech that nobody hears. It is the one live region of the talk: a talk on other channels is announced here as text and the push-to-talk icons of their cells show it. */
export function TalkStatus({ state, micId }: { state: State; micId: string }): ReactNode {
  const status = talkStatus(state.talk, isOnAir(state, micId));
  const elsewhere = status === "mutedSpeech" ? "" : onAirAnnouncement(state);
  return (
    <span role="status" data-talk={status}>
      {status !== "idle" && (
        <Badge tone={status === "onAir" ? "success" : "danger"} dot title={talkBadgeTitle(status)}>
          {talkBadge(status)}
        </Badge>
      )}
      {elsewhere !== "" && <span className="sr-only">{elsewhere}</span>}
    </span>
  );
}

/** The on-air badge on the row of a channel that has no push-to-talk icon to show it, such as one named by a single-channel talk. Visual only: TalkStatus announces the talk. */
export function ChannelOnAir({ state, channel }: { state: State; channel: Channel }): ReactNode {
  if (!isOnAir(state, channel.id) || hasPushToTalk(channel)) return null;
  return (
    <span aria-hidden="true" data-talk="onAir">
      <Badge tone="success" dot title={talkBadgeTitle("onAir")}>
        {talkBadge("onAir")}
      </Badge>
    </span>
  );
}
