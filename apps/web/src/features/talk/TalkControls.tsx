import type { ReactNode } from "react";
import type { Channel, State } from "@app/client";
import { onAirAnnouncement, statusBadge, STATUS_BADGE_LABELS, talkBadge, talkStatus, isOnAir } from "./talkLogic.ts";
import { Badge } from "../../shared/ui/Badge.tsx";
import { BadgeSlot } from "../../shared/ui/BadgeSlot.tsx";

/** The one badge of a channel row, in a slot of fixed width. */
export function ChannelBadge({ state, channel, align }: { state: State; channel: Channel; align?: "start" | "end" }): ReactNode {
  const badge = statusBadge(state, channel);
  return (
    <BadgeSlot labels={STATUS_BADGE_LABELS} align={align}>
      {badge && (
        <Badge tone={badge.tone} dot={badge.dot} title={badge.title}>
          {badge.label}
        </Badge>
      )}
    </BadgeSlot>
  );
}

/** The one live region of the talk, in the Mic row and never visible: the Mic's status and a talk on other channels, as text. */
export function TalkStatus({ state, micId }: { state: State; micId: string }): ReactNode {
  const status = talkStatus(state.talk, isOnAir(state, micId));
  const elsewhere = status === "mutedSpeech" ? "" : onAirAnnouncement(state);
  return (
    <span role="status" className="sr-only" data-talk={status}>
      {status !== "idle" && <span>{talkBadge(status)}</span>}
      {elsewhere !== "" && <span>{elsewhere}</span>}
    </span>
  );
}
