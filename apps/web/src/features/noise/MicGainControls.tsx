import { useState, type CSSProperties, type ReactNode } from "react";
import { useCore } from "../../core/core.tsx";
import { LimiterLamp } from "./LimiterLamp.tsx";
import { MIC_GAIN_MAX_DB, MIC_GAIN_STEP_DB, micGainCommand, micGainText, micGainTitle } from "./micGainLogic.ts";

type BarStyle = CSSProperties & { "--p": string };

/** Mic makeup gain (ADR-0041): 0 to +20 dB after the noise suppressor, with a lamp for the limiter that always follows it. Sits in the Mic row. */
export function MicGainControls(): ReactNode {
  const { state, online, send, meters } = useCore();
  const [dragging, setDragging] = useState<number | null>(null);
  const gain = dragging ?? state.mic.gainDb;
  const commit = (): void => {
    if (dragging === null) return;
    void send(micGainCommand(dragging));
    setDragging(null);
  };
  const style: BarStyle = { "--p": `${(gain / MIC_GAIN_MAX_DB) * 100}%` };
  return (
    <div className="mic-gain" title={micGainTitle(gain)}>
      <label className="mic-gain-label" htmlFor="mic-gain">
        Mic gain
      </label>
      <input
        id="mic-gain"
        type="range"
        className="g-slider"
        min={0}
        max={MIC_GAIN_MAX_DB}
        step={MIC_GAIN_STEP_DB}
        value={gain}
        disabled={!online}
        aria-valuetext={micGainText(gain)}
        style={style}
        onChange={(e) => setDragging(Number(e.target.value))}
        onPointerUp={commit}
        onKeyUp={commit}
        onBlur={commit}
      />
      <span className="caption mic-gain-value">{micGainText(gain)}</span>
      <LimiterLamp bus={meters} />
    </div>
  );
}
