import { useState, type ReactNode } from "react";
import { useAnnounce } from "../../shared/announce.tsx";
import type { ControlStyle } from "./controlStyle.ts";
import { useCore } from "../../core/core.tsx";
import { useRowMenu } from "../../shared/devMode.tsx";
import { MIX_META, destinationText } from "../../shared/mixMeta.ts";
import type { Mix } from "@app/client";
import { EditDialog } from "../../shared/ui/EditDialog.tsx";
import { Glyph } from "../../shared/ui/IconMark.tsx";
import { IconButton } from "../../shared/ui/IconButton.tsx";
import { LevelCell } from "./LevelCell.tsx";
import { Menu, type MenuItem } from "../../shared/ui/Menu.tsx";
import { Toggle } from "../../shared/ui/Toggle.tsx";
import { Badge } from "../../shared/ui/Badge.tsx";
import { TalkButton } from "../talk/TalkButton.tsx";
import { columnOnAir, columnSpec, columnTitle } from "../talk/talkSpec.ts";

export function MixHeader({ mix, canHide, dial }: { mix: Mix; canHide: boolean; dial: boolean }): ReactNode {
  const { state, online, send } = useCore();
  const talkSpec = columnSpec(state, mix.id);
  const announce = useAnnounce();
  const [editing, setEditing] = useState(false);
  const { label, hint, icon } = MIX_META[mix.id];
  const destination = destinationText(mix);
  const setMuted = (muted: boolean): void => {
    void send({ type: "setMixMute", mix: mix.id, muted });
    announce(`${label} mix ${muted ? "muted" : "unmuted"}`);
  };
  const menu: MenuItem[] = [
    { label: "Mute this mix", checked: mix.muted, onSelect: () => setMuted(!mix.muted) },
    { label: "Change icon", icon: "edit", onSelect: () => setEditing(true) },
    {
      label: "Hide this mix",
      icon: "visibility_off",
      disabled: !canHide,
      onSelect: () => {
        void send({ type: "setMixHidden", mix: mix.id, hidden: true });
        announce(`${label} mix hidden`);
      },
    },
    { label: "Use for Stream Deck dials", icon: "tune", disabled: dial, onSelect: () => void send({ type: "setDialMix", mix: mix.id }) },
  ];
  const context = useRowMenu(`${label} mix`, menu, mix.id);
  return (
    <div role="columnheader" className="mx-cell mx-head" data-strip data-mix={mix.id} tabIndex={-1} {...context.props}>
      <div className="mx-line">
        <Glyph glyph={mix.appearance.icon ?? icon} size={20} />
        <div className="mx-name">
          <div className="mx-mix-name">
            <span>
              {label}
              <span className="sr-only"> mix</span>
            </span>
            {dial && (
              <Badge title={`Stream Deck dials control the ${label} mix`}>Dial</Badge>
            )}
          </div>
          <span className="mx-sub" title={`${destination}. ${hint}`}>
            {destination}
          </span>
        </div>
        <Toggle
          icon={mix.muted ? "volume_off" : "volume_up"}
          pressed={mix.muted}
          disabled={!online}
          aria-label={`Mute ${label} mix`}
          title={`${mix.muted ? "Unmute" : "Mute"} everything going to ${label}. Keeps each send's own mute`}
          onChange={() => setMuted(!mix.muted)}
        />
        {talkSpec && <TalkButton spec={talkSpec} label={`Talk in ${label}`} title={columnTitle(label, columnOnAir(state, mix.id))} onAir={columnOnAir(state, mix.id)} className="mx-ptt" />}
        <Menu label={`Options for ${label} mix`} items={menu} disabled={!online} />
      </div>
      {context.element}
      {editing && (
        <EditDialog
          name={label}
          nameEditable={false}
          appearance={mix.appearance}
          fallback={icon}
          onSave={(changes) => {
            if (changes.appearance !== null) void send({ type: "setMixAppearance", mix: mix.id, appearance: changes.appearance });
          }}
          onClose={() => setEditing(false)}
        />
      )}
    </div>
  );
}

export function HiddenMixHeader({ mix }: { mix: Mix }): ReactNode {
  const { online, send } = useCore();
  const announce = useAnnounce();
  const { label, icon } = MIX_META[mix.id];
  const show = (): void => {
    void send({ type: "setMixHidden", mix: mix.id, hidden: false });
    announce(`${label} mix shown`);
  };
  const context = useRowMenu(`${label} mix`, [{ label: "Show this mix", icon: "visibility", onSelect: show }], mix.id);
  return (
    <div role="columnheader" className="mx-cell mx-head mx-hidden-cell" data-strip data-mix={mix.id} tabIndex={-1} {...context.props}>
      <div className="mx-line">
        <Glyph glyph={mix.appearance.icon ?? icon} size={20} />
        <IconButton icon="visibility" label={`Show ${label} mix`} variant="ghost" disabled={!online} onClick={show} className="mx-end" />
      </div>
      <span className="mx-sub">{label} hidden</span>
      {context.element}
    </div>
  );
}

export function MixMaster({ mix, controls }: { mix: Mix; controls: ControlStyle }): ReactNode {
  const { send } = useCore();
  const { label, icon } = MIX_META[mix.id];
  return (
    <LevelCell
      controls={controls}
      mixId={mix.id}
      mixLabel={label}
      mixGlyph={mix.appearance.icon ?? icon}
      label={`${label} master`}
      value={mix.volume}
      muted={mix.muted}
      dim={false}
      meter={{ kind: "mix", id: mix.id }}
      meterTitle="Output level"
      toggle={{
        icon: "volume_off",
        label: `Mute ${label} mix from the master row`,
        pressed: mix.muted,
        onChange: (muted) => void send({ type: "setMixMute", mix: mix.id, muted }),
      }}
      onVolume={(volume) => void send({ type: "setMixVolume", mix: mix.id, volume })}
    />
  );
}
