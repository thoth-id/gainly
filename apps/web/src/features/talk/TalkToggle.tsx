import { useState, type ReactNode } from "react";
import { useCore } from "../../core/core.tsx";
import { MIX_META } from "../../shared/mixMeta.ts";
import { Menu, type MenuItem } from "../../shared/ui/Menu.tsx";
import { TalkButton } from "./TalkButton.tsx";
import { loadTalkPrefs, saveTalkPrefs } from "./talkPrefs.ts";
import { talkSpecActive } from "@app/client";
import { modeSpec, modeTitle, TALK_MODE_LABEL, TALK_MODES, toggleCustomMix, type TalkPrefs } from "./talkSpec.ts";

/** The global Talk button of the sidebar, and a menu to pick what it does, like the modes of a Stream Deck Talk key. */
export function TalkToggle(): ReactNode {
  const { state, online } = useCore();
  const [prefs, setPrefs] = useState<TalkPrefs>(loadTalkPrefs);
  const choose = (next: TalkPrefs): void => {
    setPrefs(next);
    saveTalkPrefs(next);
  };
  const spec = modeSpec(state, prefs);
  const visible = state.mixes.filter((m) => !m.hidden);
  const items: MenuItem[] = [
    ...TALK_MODES.map((mode): MenuItem => ({ label: TALK_MODE_LABEL[mode], checked: prefs.mode === mode, onSelect: () => choose({ ...prefs, mode }) })),
    { kind: "separator" },
    { kind: "heading", label: "Custom opens (mic plays)" },
    ...visible.map((m): MenuItem => ({ label: MIX_META[m.id].label, checked: prefs.open.includes(m.id), onSelect: () => choose({ ...toggleCustomMix(prefs, "open", m.id), mode: "custom" }) })),
    { kind: "separator" },
    { kind: "heading", label: "Custom closes (mic silent)" },
    ...visible.map((m): MenuItem => ({ label: MIX_META[m.id].label, checked: prefs.close.includes(m.id), onSelect: () => choose({ ...toggleCustomMix(prefs, "close", m.id), mode: "custom" }) })),
  ];
  return (
    <div className="side-split">
      <TalkButton spec={spec} label="Talk" title={modeTitle(state, prefs)} onAir={false} pressed={spec !== null && talkSpecActive(state.talk, spec)}>
        Talk
      </TalkButton>
      <Menu className="side-menu" label="Talk mode" icon="keyboard_arrow_down" items={items} disabled={!online} />
    </div>
  );
}
