import type { KeyboardEvent, ReactNode } from "react";
import type { Channel, Effect, EffectKind } from "@app/client";
import { useAnnounce } from "../../shared/announce.tsx";
import { useCore } from "../../core/core.tsx";
import type { ControlStyle } from "../audio/controlStyle.ts";
import { keyStep, reorderMenuItems } from "../../shared/reorderLogic.ts";
import { Badge } from "../../shared/ui/Badge.tsx";
import { Fader } from "../../shared/ui/Fader.tsx";
import { Icon } from "../../shared/ui/Icon.tsx";
import { Knob } from "../../shared/ui/Knob.tsx";
import { Menu, type MenuItem } from "../../shared/ui/Menu.tsx";
import { Meter } from "../../shared/ui/Meter.tsx";
import { Toggle } from "../../shared/ui/Toggle.tsx";
import { useChainDrop, useEffectDrag } from "./EffectDrag.tsx";
import {
  addHint,
  addItemLabel,
  addProblem,
  controlLabel,
  controlTitle,
  dropMark,
  EFFECT_INFO,
  EFFECT_KINDS,
  levelTitle,
  moveCommand,
  noiseStatus,
  nudgeIndex,
  paramCommand,
  paramText,
  paramUnit,
  paramsFromUnit,
  removeAnnouncement,
  removeCommand,
  toggleAnnouncement,
  toggleCommand,
  toggleTitle,
  voiceWarning,
} from "./effectsLogic.ts";
import { LimiterLamp } from "./LimiterLamp.tsx";

interface EffectRowsProps {
  channel: Channel;
  controls: ControlStyle;
  inline: boolean;
}

/** The "add" items of a channel menu: one per kind, off with the reason beside them when the chain cannot take it. */
export function addMenuItems(channels: readonly Channel[], channelId: string, onAdd: (kind: EffectKind) => void): MenuItem[] {
  return EFFECT_KINDS.map((kind) => {
    const problem = addProblem(channels, channelId, kind);
    return { label: addItemLabel(kind), icon: EFFECT_INFO[kind].icon, hint: problem ? addHint(problem) : undefined, disabled: problem !== null, onSelect: () => onAdd(kind) };
  });
}

/** Why a drop on the channel is refused, in the channel cell. */
export function ChainNotice({ channelId }: { channelId: string }): ReactNode {
  const { reason } = useChainDrop(channelId);
  return reason && <p className="fx-reason">{reason}</p>;
}

interface StageRowProps extends EffectRowsProps {
  effect: Effect;
  index: number;
  last: boolean;
  mark: "before" | "after" | undefined;
  bad: boolean;
}

// One effect of a channel chain, drawn as a row under the channel row. It applies to every mix, so its control
// spans the mix columns once instead of repeating in each of them. Inline, it is a cell of the channel row
// instead, so the stacked layout shows it under the channel header and before the mixes.
function StageRow({ channel, effect, index, last, mark, bad, controls, inline }: StageRowProps): ReactNode {
  const { online, send } = useCore();
  const announce = useAnnounce();
  const { begin } = useEffectDrag();
  const info = EFFECT_INFO[effect.kind];
  const status = noiseStatus(effect);
  const warning = voiceWarning(channel, effect.kind);
  const count = channel.effects.length;
  const source = { kind: "effect", id: effect.id } as const;
  const disabled = !online || !effect.enabled;
  const unit = paramUnit(effect.params);
  const speak = (value: number): string => paramText(paramsFromUnit(effect.kind, value));
  const label = controlLabel(effect, channel.name);

  const move = (to: number | null): void => {
    if (to === null) return;
    void send(moveCommand(effect.id, to));
    announce(`${info.label} moved to position ${to + 1} of ${count} on ${channel.name}`);
  };
  const menu: MenuItem[] = [
    ...reorderMenuItems(index > 0 ? index - 1 : null, index < count - 1 ? index + 1 : null, move, "stack"),
    { kind: "separator" },
    {
      label: "Remove",
      icon: "delete",
      danger: true,
      onSelect: () => {
        void send(removeCommand(effect));
        announce(removeAnnouncement(effect, channel.name));
      },
    },
  ];
  const onGripKey = (e: KeyboardEvent<HTMLButtonElement>): void => {
    const step = keyStep(e.key);
    if (step === null || !online) return;
    e.preventDefault();
    move(nudgeIndex(index, count, step === 1 ? 1 : -1));
  };

  const Wrapper = inline ? "div" : "li";
  const outer = { role: inline ? "cell" : "row" };
  return (
    <Wrapper
      {...outer}
      className={inline ? "mx-subrow" : "mx-row mx-subrow"}
      data-effect-row
      data-channel-id={channel.id}
      data-stage={info.label}
      data-last={last}
      data-on={effect.enabled}
      data-fx-drop={mark}
      data-fx-bad={bad || undefined}
    >
      <div role={inline ? undefined : "rowheader"} className="mx-cell mx-stage">
        <button
          type="button"
          className="reorder-grip fx-grip"
          aria-label={`Move ${info.label} on ${channel.name}`}
          title="Drag to move, or use the up and down arrow keys"
          disabled={!online}
          onPointerDown={(e) => begin({ type: "chip", effect: effect.id }, e)}
          onKeyDown={onGripKey}
        >
          <Icon name="drag_indicator" />
        </button>
        <span className="mx-stage-name" title={warning ?? undefined}>
          {info.label}
        </span>
        <Menu className="mx-end" label={`Options for ${info.label} on ${channel.name}`} items={menu} disabled={!online} />
        <Toggle
          icon="power_settings_new"
          pressed={effect.enabled}
          disabled={!online}
          aria-label={`${info.label} on ${channel.name}`}
          title={toggleTitle(effect)}
          onChange={() => {
            void send(toggleCommand(effect));
            announce(toggleAnnouncement(effect, channel.name));
          }}
        />
      </div>
      <div role={inline ? undefined : "cell"} className="mx-cell mx-stage-body" title={controlTitle(effect, channel.name)}>
        <div className="mx-control" data-dim={!effect.enabled}>
          {controls === "knobs" ? (
            <Knob label={label} value={unit} muted={false} disabled={disabled} onChange={(v) => void send(paramCommand(effect, v))} valueText={speak} />
          ) : (
            <div className="mx-stage-fader">
              <Fader label={label} value={unit} muted={false} disabled={disabled} vertical={false} onChange={(v) => void send(paramCommand(effect, v))} valueText={speak} />
            </div>
          )}
          <span className="mx-percent mx-stage-value" aria-hidden="true">
            {paramText(effect.params)}
          </span>
          <div className="mx-stage-meter">
            <StageMeter source={source} title={levelTitle(effect, channel.name)} />
          </div>
          <span role="status" className="mx-stage-status">
            {warning && (
              <Badge tone="warning" title={warning}>
                Voice only
              </Badge>
            )}
            {status && (
              <Badge tone={status.tone} title={status.title}>
                {status.loading && (
                  <span className="g-spinner g-spinner--sm" aria-hidden="true">
                    <i />
                    <i />
                    <i />
                    <i />
                  </span>
                )}
                {status.label}
              </Badge>
            )}
            {effect.kind === "gain" && <LimiterOnGain effectId={effect.id} />}
          </span>
        </div>
      </div>
    </Wrapper>
  );
}

function LimiterOnGain({ effectId }: { effectId: string }): ReactNode {
  const { meters } = useCore();
  return <LimiterLamp bus={meters} effectId={effectId} />;
}

function StageMeter({ source, title }: { source: { kind: "effect"; id: string }; title: string }): ReactNode {
  const { meters } = useCore();
  return <Meter bus={meters} source={source} className="mx-meter" title={title} />;
}

/** A channel's effect chain, in signal order: one row per effect under the channel row (inline: cells of it). */
export function EffectRows({ channel, controls, inline }: EffectRowsProps): ReactNode {
  const { slot, reason } = useChainDrop(channel.id);
  const length = channel.effects.length;
  const bad = reason !== null && slot !== null;
  return (
    <>
      {channel.effects.map((effect, i) => (
        <StageRow key={effect.id} channel={channel} controls={controls} inline={inline} effect={effect} index={i} last={i === length - 1} mark={dropMark(slot, i, length)} bad={bad} />
      ))}
    </>
  );
}
