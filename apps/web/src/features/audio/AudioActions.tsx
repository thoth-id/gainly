import { useState, type ReactNode } from "react";
import { useAnnounce } from "../../shared/announce.tsx";
import { useCore } from "../../core/core.tsx";
import { CONTROL_STYLES, CONTROL_STYLE_LABEL, type ControlStyle } from "./controlStyle.ts";
import { hiddenMixesLabel } from "./matrixLogic.ts";
import { MIX_META } from "../../shared/mixMeta.ts";
import { shortcutAttr } from "../index.ts";
import { useAudioUi } from "./AudioUi.tsx";
import { PromptDialog } from "../../shared/ui/Dialog.tsx";
import { PauseMediaButton } from "../talk/PauseMedia.tsx";
import { Button } from "../../shared/ui/Button.tsx";
import { Popover } from "../../shared/ui/Popover.tsx";
import { SegmentedControl } from "../../shared/ui/SegmentedControl.tsx";

const CONTROL_ITEMS = CONTROL_STYLES.map((value) => ({ value, label: CONTROL_STYLE_LABEL[value] }));

function HiddenMixes(): ReactNode {
  const { state, online, send } = useCore();
  const announce = useAnnounce();
  const hidden = state.mixes.filter((m) => m.hidden);
  return (
    <Popover
      label="Hidden mixes"
      align="end"
      trigger={({ toggle, ...aria }) => (
        <Button icon="visibility" disabled={hidden.length === 0} onClick={toggle} {...aria}>
          {hiddenMixesLabel(hidden.length)}
        </Button>
      )}
    >
      <ul className="hidden-mixes">
        {hidden.map((m) => {
          const label = MIX_META[m.id].label;
          return (
            <li key={m.id}>
              <span>{label}</span>
              <Button
                size="sm"
                disabled={!online}
                aria-label={`Show ${label} mix`}
                onClick={() => {
                  void send({ type: "setMixHidden", mix: m.id, hidden: false });
                  announce(`${label} mix shown`);
                }}
              >
                Show
              </Button>
            </li>
          );
        })}
      </ul>
    </Popover>
  );
}

export function AudioActions(): ReactNode {
  const { online, send } = useCore();
  const { controlStyle, setControlStyle, openApps } = useAudioUi();
  const [adding, setAdding] = useState(false);
  return (
    <>
      <SegmentedControl<ControlStyle>
        label="Control style"
        title="Control style (K toggles)"
        aria-keyshortcuts={shortcutAttr("toggleControls")}
        items={CONTROL_ITEMS}
        value={controlStyle}
        onChange={setControlStyle}
      />
      <HiddenMixes />
      <Button icon="web_asset" title="Route apps to channels" onClick={() => openApps(null)}>
        Apps
      </Button>
      <Button icon="add" disabled={!online} onClick={() => setAdding(true)}>
        Add channel
      </Button>
      <PauseMediaButton />
      {adding && (
        <PromptDialog
          title="Add channel"
          label="Channel name"
          submitLabel="Add"
          onSubmit={(name) => void send({ type: "addChannel", name })}
          onClose={() => setAdding(false)}
        />
      )}
    </>
  );
}
