import type { ReactNode } from "react";
import { useAnnounce } from "../../shared/announce.tsx";
import { useCore } from "../../core/core.tsx";
import { shortcutAttr } from "../index.ts";
import { privacyAnnouncement, privacyCommand, privacyTitle } from "./talkLogic.ts";
import { useShortcut } from "../../shared/hooks/useShortcuts.ts";
import { Toggle } from "../../shared/ui/Toggle.tsx";

export function PrivacyButton(): ReactNode {
  const { state, online, send } = useCore();
  const announce = useAnnounce();
  const { privacy } = state;
  const toggle = (): void => {
    if (!online) return;
    void send(privacyCommand(privacy));
    announce(privacyAnnouncement(privacy));
  };
  useShortcut("privacy", toggle);
  return (
    <Toggle
      icon={privacy.enabled ? "visibility_off" : "visibility"}
      pressed={privacy.enabled}
      disabled={!online}
      title={privacyTitle(privacy)}
      aria-keyshortcuts={shortcutAttr("privacy")}
      onChange={toggle}
    >
      Privacy
    </Toggle>
  );
}
