import { useId, type ReactNode } from "react";
import { useAnnounce } from "../../shared/announce.tsx";
import { useCore } from "../../core/core.tsx";
import { displayName, findDevice, type DeviceRole } from "../devices/devicesLogic.ts";
import { summaryParts, summaryText } from "../devices/deviceInfoLogic.ts";
import type { Device } from "@app/client";
import { Icon } from "../../shared/ui/Icon.tsx";

interface DeviceSelectProps {
  role: DeviceRole;
  label: string;
  devices: Device[];
  selectedUid: string | null;
}

// The device in use for a role, with its facts under it. Absent devices are listed only while they are the one in use.
function DeviceSelect({ role, label, devices, selectedUid }: DeviceSelectProps): ReactNode {
  const { online, send, state } = useCore();
  const announce = useAnnounce();
  const id = useId();
  const current = findDevice(devices, selectedUid);
  const listed = devices.filter((d) => d.present || d.uid === selectedUid);
  const facts = current === null ? "" : summaryText(summaryParts({ device: current, info: state.devices.info[current.uid], role, own: false, product: state.product }));
  return (
    <div className="mx-field">
      <label className="mx-caption" htmlFor={id}>
        {label}
      </label>
      <div className="g-native">
        <select
          id={id}
          className="g-input g-native-select"
          value={selectedUid ?? ""}
          disabled={!online}
          onChange={(e) => {
            const device = devices.find((d) => d.uid === e.target.value);
            if (!device) return;
            void send({ type: "selectDevice", role, uid: device.uid });
            announce(`${label}: ${displayName(device)}`);
          }}
        >
          {current === null && (
            <option value="" disabled>
              None
            </option>
          )}
          {listed.map((d) => (
            <option key={d.uid} value={d.uid}>
              {displayName(d)}
              {d.present ? "" : " (not found)"}
            </option>
          ))}
        </select>
        <Icon name="keyboard_arrow_down" className="g-native-icon" />
      </div>
      {facts !== "" && (
        <span className="caption mx-facts" title={facts}>
          {facts}
        </span>
      )}
    </div>
  );
}

export function DeviceSelects(): ReactNode {
  const { state } = useCore();
  return (
    <>
      <h3 className="g-h3">Mic and output</h3>
      <DeviceSelect role="mic" label="Mic" devices={state.devices.inputs} selectedUid={state.selection.micUid} />
      <DeviceSelect role="personalOutput" label="Personal output" devices={state.devices.outputs} selectedUid={state.selection.personalOutputUid} />
    </>
  );
}
