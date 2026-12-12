import { useState, type CSSProperties, type ReactNode } from "react";
import { useAnnounce } from "../../shared/announce.tsx";
import { useCore } from "../../core/core.tsx";
import { noiseAnnouncement, noiseStatus, noiseStrengthCommand, noiseStrengthText, noiseToggleCommand, noiseToggleTitle } from "./noiseLogic.ts";
import { micProcessed } from "./micGainLogic.ts";
import { Meter } from "../../shared/ui/Meter.tsx";
import { Badge } from "../../shared/ui/Badge.tsx";
import { Toggle } from "../../shared/ui/Toggle.tsx";

type BarStyle = CSSProperties & { "--p": string };

/** Noise suppression on the mic (ADR-0040): the toggle, the strength while it is on and what the engine is doing. Sits in the Mic row. */
export function NoiseControls(): ReactNode {
  const { state, online, send, meters } = useCore();
  const announce = useAnnounce();
  const noise = state.noiseSuppression;
  const status = noiseStatus(noise);
  const [dragging, setDragging] = useState<number | null>(null);
  const strength = dragging ?? noise.strength;
  const commit = (): void => {
    if (dragging === null) return;
    void send(noiseStrengthCommand(dragging));
    setDragging(null);
  };
  const mic = state.channels.find((c) => c.kind === "mic");
  const style: BarStyle = { "--p": `${strength * 100}%` };
  return (
    <div className="noise">
      <Toggle
        icon="graphic_eq"
        pressed={noise.enabled}
        disabled={!online}
        aria-label="Noise suppression"
        title={noiseToggleTitle(noise)}
        onChange={() => {
          void send(noiseToggleCommand(noise));
          announce(noiseAnnouncement(!noise.enabled));
        }}
      >
        Noise suppression
      </Toggle>
      <span role="status" className="noise-status">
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
      </span>
      {mic && micProcessed(noise.state === "active", state.mic.gainDb) && (
        <div className="noise-level" role="img" aria-label="Mic level after processing">
          <Meter bus={meters} source={{ kind: "processed", id: mic.id }} className="mx-meter" title="Mic level after noise suppression, gain and limiter" />
        </div>
      )}
      {noise.enabled && (
        <>
          <input
            type="range"
            className="g-slider"
            min={0}
            max={1}
            step={0.05}
            value={strength}
            disabled={!online}
            aria-label="Noise suppression strength"
            aria-valuetext={noiseStrengthText(strength)}
            style={style}
            onChange={(e) => setDragging(Number(e.target.value))}
            onPointerUp={commit}
            onKeyUp={commit}
            onBlur={commit}
          />
          <span className="caption" aria-hidden="true">
            {noiseStrengthText(strength)}
          </span>
        </>
      )}
    </div>
  );
}
