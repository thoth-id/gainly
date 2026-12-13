import { useId, type ReactNode } from "react";
import { useAnnounce } from "../../shared/announce.tsx";
import { useCore } from "../../core/core.tsx";
import { talkToggleAnnouncement, talkToggleCommand, talkToggleTitle } from "./talkLogic.ts";
import { Toggle } from "../../shared/ui/Toggle.tsx";

export function TalkToggle(): ReactNode {
  const { state, online, send } = useCore();
  const announce = useAnnounce();
  const { talk } = state;
  const reasonId = useId();
  const command = talkToggleCommand(state);
  const title = talkToggleTitle(state);
  const unavailable = !online || command === null;
  return (
    <>
      <Toggle
        icon="mic"
        pressed={talk.active !== null}
        aria-disabled={unavailable}
        aria-describedby={reasonId}
        title={title}
        onChange={() => {
          if (!command || unavailable) return;
          void send(command);
          announce(talkToggleAnnouncement(talk));
        }}
      >
        Talk
      </Toggle>
      <span id={reasonId} className="sr-only">
        {title}
      </span>
    </>
  );
}
