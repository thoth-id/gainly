import type { ReactNode } from "react";
import { useAnnounce } from "../../shared/announce.tsx";
import { useCore } from "../../core/core.tsx";
import { mediaAnnouncement, mediaHints, mediaIsPaused, mediaLabel, mediaToggleCommand } from "./mediaLogic.ts";
import type { MediaPause } from "@app/client";
import { shortcutAttr } from "../index.ts";
import { useShortcut } from "../../shared/hooks/useShortcuts.ts";
import { Alert } from "../../shared/ui/Alert.tsx";
import { Toggle } from "../../shared/ui/Toggle.tsx";

export function usePauseMedia(): { media: MediaPause; toggle: () => void } {
  const { state, online, send } = useCore();
  const announce = useAnnounce();
  const media = state.mediaPause;
  const toggle = (): void => {
    if (!online) return;
    void send(mediaToggleCommand(media));
    announce(mediaAnnouncement(media));
  };
  return { media, toggle };
}

/** Registers the Pause media shortcut once for the whole shell, so it works on every view. */
export function PauseMediaShortcut(): ReactNode {
  const { toggle } = usePauseMedia();
  useShortcut("pauseMedia", toggle);
  return null;
}

export function PauseMediaButton(): ReactNode {
  const { media, toggle } = usePauseMedia();
  const { online } = useCore();
  return (
    <Toggle
      icon="pause"
      pressed={mediaIsPaused(media)}
      disabled={!online}
      title={mediaLabel(media)}
      aria-keyshortcuts={shortcutAttr("pauseMedia")}
      onChange={toggle}
    >
      Pause media
    </Toggle>
  );
}

export function PauseMediaHints(): ReactNode {
  const { state } = useCore();
  const hints = mediaHints(state.mediaPause.skipped);
  if (hints.length === 0) return null;
  return (
    <Alert tone="warning">
      {hints.map((hint) => (
        <p key={hint}>{hint}</p>
      ))}
    </Alert>
  );
}
