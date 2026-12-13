import type { KeyboardEvent, MouseEvent, ReactNode } from "react";
import { useCore } from "../../core/core.tsx";
import type { LevelKey } from "../../core/meterBus.ts";
import { volumePercent, type MixId, type GlyphId } from "@app/client";
import { shortcutAttr } from "../index.ts";
import { Fader } from "../../shared/ui/Fader.tsx";
import { Knob } from "../../shared/ui/Knob.tsx";
import { Meter } from "../../shared/ui/Meter.tsx";
import { Toggle } from "../../shared/ui/Toggle.tsx";
import { Glyph } from "../../shared/ui/IconMark.tsx";
import { TalkButton } from "../talk/TalkButton.tsx";
import type { TalkSpec } from "@app/client";
import { Menu, useContextMenu, type MenuItem } from "../../shared/ui/Menu.tsx";
import type { ControlStyle } from "./controlStyle.ts";
import type { IconName } from "../../shared/ui/Icon.tsx";

interface LevelCellProps {
  controls: ControlStyle;
  mixLabel: string;
  mixGlyph: GlyphId;
  mixId: MixId;
  label: string;
  value: number;
  muted: boolean;
  dim: boolean;
  meter: LevelKey;
  meterTitle: string;
  toggle: { icon: IconName; label: string; pressed: boolean; onChange: (pressed: boolean) => void };
  onVolume: (volume: number) => void;
  /** Shown left of the mute toggle while the send has push-to-talk; clicking it turns that off. */
  /** The options of this send, from the button after the mute toggle and from a right-click on the cell. */
  menu?: { label: string; items: MenuItem[] };
  pushToTalk?: { spec: TalkSpec; label: string; title: string; onAir: boolean };
  children?: ReactNode;
}

// One cell of the send matrix: a fader or a knob with its percent and the toggle of the send (or the mute of a mix
// master), and the post-fader meter. The buttons share the line of the percent and the meter runs under them. [data-mix-cell] and [data-mute] are what the M and [ ] shortcuts look for.
export function LevelCell({ controls, mixLabel, mixGlyph, mixId, label, value, muted, dim, meter, meterTitle, toggle, onVolume, pushToTalk, menu, children }: LevelCellProps): ReactNode {
  const { online, meters } = useCore();
  const percent = volumePercent(value);
  const context = useContextMenu(menu?.label ?? "", menu?.items ?? []);
  // The cell's menu wins over the row's: the event stops here once the cell has opened its own.
  const onContextMenu = (e: MouseEvent<HTMLElement>): void => {
    context.props.onContextMenu(e);
    if (e.defaultPrevented) e.stopPropagation();
  };
  const onKeyDown = (e: KeyboardEvent<HTMLElement>): void => {
    context.props.onKeyDown(e);
    if (e.defaultPrevented) e.stopPropagation();
  };
  const level = <Meter bus={meters} source={meter} className="mx-meter" title={meterTitle} />;
  const mute = (
    <>
      {pushToTalk && <TalkButton spec={pushToTalk.spec} label={pushToTalk.label} title={pushToTalk.title} onAir={pushToTalk.onAir} className="mx-ptt" />}
      <Toggle
        data-mute
        icon={toggle.icon}
        pressed={toggle.pressed}
        disabled={!online}
        aria-label={toggle.label}
        aria-keyshortcuts={shortcutAttr("toggleMute")}
        onChange={toggle.onChange}
      />
      {menu && <Menu className="mx-cell-menu" label={menu.label} items={menu.items} disabled={!online} />}
    </>
  );
  return (
    <div role="cell" className="mx-cell mx-level" data-mix={mixId} data-mix-cell data-dim={dim} {...(menu ? { onContextMenu, onKeyDown } : {})}>
      {context.element}
      <span className="mx-mix" aria-hidden="true">
        <Glyph glyph={mixGlyph} size={20} />
        {mixLabel}
      </span>
      {controls === "knobs" ? (
        <div className="mx-line">
          <div className="mx-control mx-knob" data-dim={dim}>
            <Knob label={label} value={value} muted={muted} disabled={!online} onChange={onVolume} />
          </div>
          <div className="mx-stack">
            <div className="mx-line">
              <div className="mx-control" data-dim={dim}>
                <span className="mx-percent" aria-hidden="true">
                  {percent}%
                </span>
              </div>
              {mute}
            </div>
            <div className="mx-control mx-meter-line" data-dim={dim}>
              {level}
            </div>
          </div>
        </div>
      ) : (
        <>
          <div className="mx-line">
            <div className="mx-control mx-fader" data-dim={dim}>
              <Fader label={label} value={value} muted={muted} disabled={!online} vertical={false} onChange={onVolume} />
              <span className="mx-percent mx-percent-sm" aria-hidden="true">
                {percent}%
              </span>
            </div>
            {mute}
          </div>
          <div className="mx-control mx-meter-line" data-dim={dim}>
            {level}
          </div>
        </>
      )}
      {children}
    </div>
  );
}
