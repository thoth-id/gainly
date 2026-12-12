import type { ReactNode } from "react";
import { useAnnounce } from "../../shared/announce.tsx";
import { useCore } from "../../core/core.tsx";
import type { LevelKey } from "../../core/meterBus.ts";
import type { ControlStyle } from "../audio/controlStyle.ts";
import { Badge } from "../../shared/ui/Badge.tsx";
import { Fader } from "../../shared/ui/Fader.tsx";
import { Knob } from "../../shared/ui/Knob.tsx";
import { Meter } from "../../shared/ui/Meter.tsx";
import { PeakReadout } from "../../shared/ui/PeakReadout.tsx";
import { peakDbText } from "../../shared/levels.ts";
import { Toggle } from "../../shared/ui/Toggle.tsx";
import { LimiterLamp } from "./LimiterLamp.tsx";
import { gainFromUnit, gainToUnit, micGainAnnouncement, micGainCommand, micGainSwitchCommand, micGainSwitchTitle, micGainText, micGainTitle } from "./micGainLogic.ts";
import { noiseAnnouncement, noiseStatus, noiseStrengthCommand, noiseStrengthText, noiseStrengthTitle, noiseToggleCommand, noiseToggleTitle } from "./noiseLogic.ts";

interface ChainProps {
  controls: ControlStyle;
  inline: boolean;
}

interface StageRowProps {
  name: string;
  last: boolean;
  enabled: boolean;
  toggleTitle: string;
  onToggle: () => void;
  status: ReactNode;
  controls: ControlStyle;
  label: string;
  title: string;
  value: number;
  valueText: string;
  speak: (value: number) => string;
  onChange: (value: number) => void;
  meter: LevelKey;
  meterTitle: string;
  inline: boolean;
}

// One stage of the mic chain, drawn as a row under the Mic row. It applies to every mix, so its control
// spans the mix columns once instead of repeating in each of them. Inline, it is a cell of the Mic row
// instead, so the stacked layout shows it under the Mic header and before the mixes.
function StageRow({ name, last, enabled, toggleTitle, onToggle, status, controls, label, title, value, valueText, speak, onChange, meter, meterTitle, inline }: StageRowProps): ReactNode {
  const { online, meters } = useCore();
  const level = <Meter bus={meters} source={meter} className="mx-meter" title={meterTitle} />;
  const disabled = !online || !enabled;
  const Wrapper = inline ? "div" : "li";
  const outer = { role: inline ? "cell" : "row" };
  return (
    <Wrapper {...outer} className={inline ? "mx-subrow" : "mx-row mx-subrow"} data-stage={name} data-last={last} data-on={enabled}>
      <div role={inline ? undefined : "rowheader"} className="mx-cell mx-stage">
        <span className="mx-stage-name">{name}</span>
        <span role="status" className="mx-stage-status">
          {status}
        </span>
        <Toggle className="mx-end" icon="power_settings_new" pressed={enabled} disabled={!online} aria-label={name} title={toggleTitle} onChange={onToggle} />
      </div>
      <div role={inline ? undefined : "cell"} className="mx-cell mx-stage-body" title={title}>
        <span className="mx-all" aria-hidden="true">
          All mixes
        </span>
        <div className="mx-control" data-dim={!enabled}>
          {controls === "knobs" ? (
            <Knob label={label} value={value} muted={false} disabled={disabled} onChange={onChange} valueText={speak} />
          ) : (
            <div className="mx-stage-fader">
              <Fader label={label} value={value} muted={false} disabled={disabled} vertical={false} onChange={onChange} valueText={speak} />
            </div>
          )}
          <span className="mx-percent mx-stage-value" aria-hidden="true">
            {valueText}
          </span>
          <div className="mx-stage-meter">{level}</div>
          <PeakReadout source={meter} format={peakDbText} className="mx-stage-peak" />
        </div>
      </div>
    </Wrapper>
  );
}

function NoiseStage({ controls, inline }: ChainProps): ReactNode {
  const { state, send } = useCore();
  const announce = useAnnounce();
  const noise = state.noiseSuppression;
  const status = noiseStatus(noise);
  const mic = state.channels.find((c) => c.kind === "mic");
  if (!mic) return null;
  return (
    <StageRow
      name="Noise suppression"
      last={false}
      enabled={noise.enabled}
      toggleTitle={noiseToggleTitle(noise)}
      onToggle={() => {
        void send(noiseToggleCommand(noise));
        announce(noiseAnnouncement(!noise.enabled));
      }}
      status={
        status && (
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
        )
      }
      controls={controls}
      label="Noise suppression strength"
      title={noiseStrengthTitle(noise.enabled)}
      value={noise.strength}
      valueText={noiseStrengthText(noise.strength)}
      speak={noiseStrengthText}
      onChange={(strength) => void send(noiseStrengthCommand(strength))}
      meter={{ kind: "denoised", id: mic.id }}
      inline={inline}
      meterTitle="Mic level after noise suppression"
    />
  );
}

function GainStage({ controls, inline }: ChainProps): ReactNode {
  const { state, send, meters } = useCore();
  const announce = useAnnounce();
  const { gainDb, gainEnabled } = state.mic;
  const mic = state.channels.find((c) => c.kind === "mic");
  if (!mic) return null;
  return (
    <StageRow
      name="Gain"
      last
      enabled={gainEnabled}
      toggleTitle={micGainSwitchTitle(gainEnabled)}
      onToggle={() => {
        void send(micGainSwitchCommand(!gainEnabled));
        announce(micGainAnnouncement(!gainEnabled));
      }}
      status={<LimiterLamp bus={meters} />}
      controls={controls}
      label="Mic gain"
      title={micGainTitle(gainDb)}
      value={gainToUnit(gainDb)}
      valueText={micGainText(gainDb)}
      speak={(unit) => micGainText(gainFromUnit(unit))}
      onChange={(unit) => void send(micGainCommand(gainFromUnit(unit)))}
      meter={{ kind: "processed", id: mic.id }}
      inline={inline}
      meterTitle="Mic level after gain and limiter"
    />
  );
}

/** The mic signal chain (ADR-0040, ADR-0041) as two rows under the Mic row, in signal order: noise suppression, then gain with its limiter. */
export function MicChain({ controls, inline }: ChainProps): ReactNode {
  return (
    <>
      <NoiseStage controls={controls} inline={inline} />
      <GainStage controls={controls} inline={inline} />
    </>
  );
}
