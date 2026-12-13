import { useState, type ReactNode } from "react";
import { useAnnounce } from "../../shared/announce.tsx";
import type { ControlStyle } from "./controlStyle.ts";
import type { MatrixLayout } from "./layout.ts";
import { useCore } from "../../core/core.tsx";
import { useRowMenu } from "../../shared/devMode.tsx";
import { reorderMenuItems } from "../../shared/reorderLogic.ts";
import { appsRow, channelSubtitle } from "./matrixLogic.ts";
import { CHANNEL_ICON, MIX_META } from "../../shared/mixMeta.ts";
import { displayName, findDevice } from "../devices/devicesLogic.ts";
import { volumePercent, type Channel, type MixId } from "@app/client";
import { acceptsApps, type AppItem } from "./routing.ts";
import type { GripProps, ItemAttrs } from "../../shared/hooks/useReorder.ts";
import { AppIcon } from "../../shared/ui/AppIcon.tsx";
import { ConfirmDialog } from "../../shared/ui/Dialog.tsx";
import { EditDialog } from "../../shared/ui/EditDialog.tsx";
import { LevelCell } from "./LevelCell.tsx";
import { Menu, type MenuItem } from "../../shared/ui/Menu.tsx";
import { Glyph } from "../../shared/ui/IconMark.tsx";
import { Meter } from "../../shared/ui/Meter.tsx";
import { ReorderGrip } from "../../shared/ui/ReorderGrip.tsx";
import { addMenuItems, ChainNotice, EffectRows } from "../effects/EffectRows.tsx";
import { useChainDrop } from "../effects/EffectDrag.tsx";
import { addCommand, EFFECT_INFO } from "../effects/effectsLogic.ts";
import { ChannelBadge, TalkStatus } from "../talk/TalkControls.tsx";
import { TalkButton } from "../talk/TalkButton.tsx";
import { cellLabel, cellSpec, cellTitle, rowOnAir, rowSpec, rowTitle } from "../talk/talkSpec.ts";
import { isPushToTalk, pushToTalkAnnouncement, pushToTalkCommand, pushToTalkOnAir, sendItems, sendMenuItems } from "../talk/talkLogic.ts";
import { Tile } from "../../shared/ui/Tile.tsx";
import { Toggle } from "../../shared/ui/Toggle.tsx";

interface ChannelRowProps {
  channel: Channel;
  index: number;
  count: number;
  controls: ControlStyle;
  layout: MatrixLayout;
  apps: AppItem[];
  itemAttrs: ItemAttrs;
  gripProps: GripProps;
  onOpenApps: (channelId: string) => void;
  editing: boolean;
  onEdit: (editing: boolean) => void;
}

function AppsButton({ channel, apps, subtitle, onOpen }: { channel: Channel; apps: AppItem[]; subtitle: string; onOpen: (channelId: string) => void }): ReactNode {
  const { shown, caption } = appsRow(apps, subtitle);
  const names = apps.map((a) => a.name).join(", ");
  return (
    <button
      type="button"
      className="mx-apps"
      aria-label={apps.length === 0 ? `${channel.name} has no apps. Edit apps` : `${channel.name} apps: ${names}. Edit apps`}
      title="Edit apps"
      onClick={() => onOpen(channel.id)}
    >
      {shown.map((a) => (
        <span key={a.bundleId} title={a.running ? a.name : `${a.name} (not running)`}>
          <AppIcon bundleId={a.bundleId} version={a.iconVersion} dim={!a.running} />
        </span>
      ))}
      {caption !== "" && <span className="mx-sub">{caption}</span>}
    </button>
  );
}

export function ChannelRow({ channel, index, count, controls, layout, apps, itemAttrs, gripProps, onOpenApps, editing, onEdit }: ChannelRowProps): ReactNode {
  const { online, send, state, meters } = useCore();
  const announce = useAnnounce();
  const chainDrop = useChainDrop(channel.id);
  const [dialog, setDialog] = useState<"remove" | null>(null);

  const fixed = channel.kind === "system" || channel.kind === "alerts" || channel.kind === "soundboard";
  const sendActions = {
    onPushToTalk: (mix: MixId, enabled: boolean) => {
      void send(pushToTalkCommand(channel, mix, enabled));
      announce(pushToTalkAnnouncement(channel, MIX_META[mix].label, enabled));
    },
    onMute: (mix: MixId, muted: boolean) => void send({ type: "setMute", channel: channel.id, mix, muted }),
  };
  const muteChannel = (muted: boolean): void => {
    void send({ type: "setChannelMute", channel: channel.id, muted });
    announce(`${channel.name} ${muted ? "muted" : "unmuted"} in all mixes`);
  };
  const sendMenu = sendMenuItems(channel, state.mixes, {
    ...sendActions,
    label: (mix) => MIX_META[mix].label,
    mark: (mix) => <Glyph glyph={mix.appearance.icon ?? MIX_META[mix.id].icon} size={16} />,
  });
  const menu: MenuItem[] = [
    ...(fixed ? [] : [{ label: "Edit", icon: "edit" as const, onSelect: () => onEdit(true) }]),
    ...addMenuItems(state.channels, channel.id, (kind) => {
      void send(addCommand(channel.id, kind));
      announce(`${EFFECT_INFO[kind].label} added to ${channel.name}`);
    }),
    { kind: "separator" as const },
    { label: "Mute in all mixes", checked: channel.muted, onSelect: () => muteChannel(!channel.muted) },
    ...(sendMenu.length > 0 ? [{ kind: "separator" as const }, ...sendMenu] : []),
    { kind: "separator" },
    ...reorderMenuItems(index > 0 ? index - 1 : null, index < count - 1 ? index + 1 : null, (to) => void send({ type: "moveChannel", channel: channel.id, index: to })),
  ];
  if (channel.kind === "app") {
    menu.push({ kind: "separator" }, { label: "Remove channel", icon: "delete", danger: true, onSelect: () => setDialog("remove") });
  }
  const context = useRowMenu(channel.name, menu, channel.id);

  const mic = channel.kind === "mic" ? state.mic : null;
  const micOff = mic !== null && !mic.enabled;
  const micDevice = findDevice(state.devices.inputs, state.selection.micUid);
  const subtitle = channelSubtitle(channel.kind, { micDevice: micDevice && displayName(micDevice), sounds: state.sounds.length });
  const glyph = channel.appearance.icon ?? CHANNEL_ICON[channel.kind];
  const edit = (): void => onEdit(true);
  const talkSpec = rowSpec(state, channel);
  const onAir = (mix: MixId): boolean => pushToTalkOnAir(state, channel.id, mix);

  return (
    <>
      <li role="row" className="mx-row" data-strip data-channel-id={channel.id} data-kind={channel.kind} data-off={micOff ? "true" : undefined} data-fx-drop={chainDrop.slot === 0 && channel.effects.length === 0 ? "after" : undefined} data-fx-bad={chainDrop.reason !== null || undefined} tabIndex={-1} {...itemAttrs} {...context.props}>
        <div role="rowheader" className="mx-cell mx-channel">
          <div className="mx-line">
            <ReorderGrip name={channel.name} props={gripProps} />
            <Tile glyph={glyph} action={fixed ? undefined : { label: `Edit ${channel.name}`, title: "Edit", disabled: !online, onClick: edit }} />
            <div className="mx-name">
              {fixed ? (
                <span className="mx-name-btn">{channel.name}</span>
              ) : (
                <button type="button" className="mx-name-btn" title={`${channel.name}. Click to edit`} disabled={!online} onClick={edit}>
                  {channel.name}
                </button>
              )}
              {acceptsApps(channel) ? <AppsButton channel={channel} apps={apps} subtitle={subtitle} onOpen={onOpenApps} /> : <span className="mx-sub">{subtitle}</span>}
            </div>
            {mic && (
              <Toggle
                icon="power_settings_new"
                pressed={mic.enabled}
                disabled={!online}
                aria-label="Mic power"
                title={mic.enabled ? "Switch the mic off" : "Switch the mic on"}
                onChange={() => void send({ type: "setMicEnabled", enabled: !mic.enabled })}
              />
            )}
            <Toggle
              icon={channel.muted ? "volume_off" : "volume_up"}
              pressed={channel.muted}
              disabled={!online}
              aria-label={`Mute ${channel.name} in all mixes`}
              title={channel.muted ? "Unmute in all mixes. Each mix keeps its own mute" : "Mute in all mixes. Each mix keeps its own mute"}
              onChange={() => muteChannel(!channel.muted)}
            />
            {talkSpec && <TalkButton spec={talkSpec} label={`Talk on ${channel.name}`} title={rowTitle(channel, rowOnAir(state, channel))} onAir={rowOnAir(state, channel)} className="mx-ptt" />}
            <Menu className="mx-options" label={`Options for ${channel.name}`} items={menu} disabled={!online} />
          </div>
          {context.element}
          <div className="mx-line">
            <Meter bus={meters} source={{ kind: "channel", id: channel.id }} className="mx-meter" title="Input level" />
            <ChannelBadge state={state} channel={channel} />
          </div>
          <ChainNotice channelId={channel.id} />
          {mic && <TalkStatus state={state} micId={channel.id} />}
        </div>
        {layout === "stacked" && <EffectRows channel={channel} controls={controls} inline />}
        {state.mixes.map((mix) => {
          if (mix.hidden) {
            return (
              <div key={mix.id} role="cell" className="mx-cell mx-hidden-cell">
                {volumePercent(channel.sends[mix.id].volume)}%
              </div>
            );
          }
          const sendState = channel.sends[mix.id];
          const label = MIX_META[mix.id].label;
          return (
            <LevelCell
              key={mix.id}
              controls={controls}
              mixId={mix.id}
              mixLabel={label}
              mixGlyph={mix.appearance.icon ?? MIX_META[mix.id].icon}
              label={`${channel.name} to ${label}`}
              value={sendState.volume}
              muted={sendState.muted || channel.muted || mix.muted}
              dim={sendState.muted || channel.muted || mix.muted || micOff}
              meter={{ kind: "send", id: channel.id, mix: mix.id }}
              meterTitle="Level after the fader"
              toggle={{
                icon: sendState.muted ? "volume_off" : "volume_up",
                label: `Send ${channel.name} to ${label}`,
                pressed: !sendState.muted,
                onChange: (on) => void send({ type: "setMute", channel: channel.id, mix: mix.id, muted: !on }),
              }}
              onVolume={(volume) => void send({ type: "setVolume", channel: channel.id, mix: mix.id, volume })}
              menu={{ label: `Options for ${channel.name} to ${label}`, items: sendItems(channel, mix.id, sendActions) }}
              pushToTalk={
                isPushToTalk(channel, mix.id)
                  ? { spec: cellSpec(channel, mix.id), label: cellLabel(channel, label), title: cellTitle(channel, label, onAir(mix.id)), onAir: onAir(mix.id) }
                  : undefined
              }
            />
          );
        })}
        {editing && !fixed && (
          <EditDialog
            name={channel.name}
            nameEditable
            appearance={channel.appearance}
            fallback={CHANNEL_ICON[channel.kind]}
            onSave={(changes) => {
              if (changes.name !== null) void send({ type: "renameChannel", channel: channel.id, name: changes.name });
              if (changes.appearance !== null) void send({ type: "setChannelAppearance", channel: channel.id, appearance: changes.appearance });
            }}
            onClose={() => onEdit(false)}
          />
        )}
        {dialog === "remove" && (
          <ConfirmDialog
            title={`Remove ${channel.name}?`}
            message="Apps routed to this channel go back to following System."
            confirmLabel="Remove channel"
            onConfirm={() => void send({ type: "removeChannel", channel: channel.id })}
            onClose={() => setDialog(null)}
          />
        )}
      </li>
      {layout === "grid" && <EffectRows channel={channel} controls={controls} inline={false} />}
    </>
  );
}
