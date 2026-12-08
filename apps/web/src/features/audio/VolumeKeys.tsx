import type { ReactNode } from "react";
import { useAnnounce } from "../../shared/announce.tsx";
import { useCore } from "../../core/core.tsx";
import { HARDWARE_VOLUME_OPTIONS, hardwareVolumeAnnouncement, hardwareVolumeCaption, hardwareVolumeLabel, hardwareVolumeTitle } from "./hardwareVolumeLogic.ts";
import type { HardwareVolume, State } from "@app/client";
import { SegmentedControl } from "../../shared/ui/SegmentedControl.tsx";

const ITEMS = HARDWARE_VOLUME_OPTIONS.map((value) => ({ value, label: hardwareVolumeLabel(value) }));

// What the Mac volume keys and the Virtual Output slider act on (ADR-0024).
export function VolumeKeys({ state }: { state: State }): ReactNode {
  const { online, send } = useCore();
  const announce = useAnnounce();
  return (
    <>
      <h3 className="g-h3">Volume keys</h3>
      <SegmentedControl<HardwareVolume>
        label="Volume keys"
        title={hardwareVolumeTitle(state.hardwareVolume)}
        items={ITEMS}
        value={state.hardwareVolume}
        disabled={!online}
        onChange={(mode) => {
          void send({ type: "setHardwareVolume", hardwareVolume: mode });
          announce(hardwareVolumeAnnouncement(mode));
        }}
      />
      <span className="mx-caption">{hardwareVolumeCaption(state)}</span>
    </>
  );
}
