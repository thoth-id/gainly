import type { ReactNode } from "react";
import { useCore } from "../../core/core.tsx";
import type { Permission } from "@app/client";
import { captureState, CAPTURE_LABEL, videoStatusTitle, type CaptureState } from "../../shared/captureLogic.ts";
import { Badge, type Tone } from "../../shared/ui/Badge.tsx";
import { BadgeSlot } from "../../shared/ui/BadgeSlot.tsx";
import { Button } from "../../shared/ui/Button.tsx";
import { Switch } from "../../shared/ui/Switch.tsx";

const CAPTURE_TONE: Record<CaptureState, Tone> = { live: "success", idle: "neutral", off: "neutral" };

export function VideoCaptureBadge(): ReactNode {
  const { video } = useCore().state;
  const state = captureState(video.enabled, video.active);
  return (
    <BadgeSlot labels={Object.values(CAPTURE_LABEL)}>
      <Badge tone={CAPTURE_TONE[state]} dot={state === "live"} title={videoStatusTitle(video)}>
        {CAPTURE_LABEL[state]}
      </Badge>
    </BadgeSlot>
  );
}

export function CaptureCell(): ReactNode {
  const { state, online, send } = useCore();
  return (
    <div className="video-cell">
      <span className="video-cell-title">Video capture</span>
      <Switch
        label="On while something watches"
        checked={state.video.enabled}
        disabled={!online}
        onChange={(enabled) => void send({ type: "setVideoEnabled", enabled })}
      />
      <span>
        <VideoCaptureBadge />
      </span>
    </div>
  );
}

export function OutputCell(): ReactNode {
  const { open } = useCore().state.video.outputWindow;
  return (
    <div className="video-cell">
      <span className="video-cell-title">Output window</span>
      <span className="video-cell-text">{open ? "Open" : "Closed"}</span>
    </div>
  );
}

const PERMISSION: Record<Permission, { label: string; tone: Tone }> = {
  granted: { label: "granted", tone: "success" },
  denied: { label: "denied", tone: "danger" },
  notDetermined: { label: "not asked", tone: "neutral" },
};

function PermissionRow({ kind, label, value }: { kind: "camera" | "screen"; label: string; value: Permission }): ReactNode {
  const { online, send } = useCore();
  const { label: word, tone } = PERMISSION[value];
  return (
    <li className="video-row">
      <span className="video-pick">
        <span className="truncate video-name">{label}</span>
      </span>
      <Badge tone={tone}>{word}</Badge>
      {value !== "granted" && (
        <Button size="sm" disabled={!online} aria-label={`Request ${label} permission`} onClick={() => void send({ type: "requestPermission", kind })}>
          Request
        </Button>
      )}
    </li>
  );
}

export function PermissionsCard(): ReactNode {
  const { camera, screen } = useCore().state.video.permissions;
  return (
    <section className="video-permissions" aria-labelledby="perm-h">
      <div className="video-colhead">
        <h2 className="g-h3" id="perm-h">
          Permissions
        </h2>
      </div>
      <ul>
        <PermissionRow kind="camera" label="Camera" value={camera} />
        <PermissionRow kind="screen" label="Screen recording" value={screen} />
      </ul>
      {camera === "denied" && <p className="video-note">Allow the app in System Settings &gt; Privacy &amp; Security &gt; Camera.</p>}
      {screen !== "granted" && (
        <p className="video-note">
          Screen capture needs System Settings &gt; Privacy &amp; Security &gt; Screen &amp; System Audio Recording. Enable the app there, then restart it if the status
          does not change.
        </p>
      )}
    </section>
  );
}
