import { type ReactNode } from "react";
import { useAnnounce } from "../../shared/announce.tsx";
import { useCore } from "../../core/core.tsx";
import { absentNote, batteryName, batteryParts, bluetoothModel, detailSections, transportLabel, type DetailRow, type DetailSection } from "./deviceInfoLogic.ts";
import { canForget, deviceIcon, displayName, type DeviceRole } from "./devicesLogic.ts";
import { DevId, useDevMode } from "../../shared/devMode.tsx";
import type { Device } from "@app/client";
import { AppIcon } from "../../shared/ui/AppIcon.tsx";
import { Dialog } from "../../shared/ui/Dialog.tsx";
import { Tile } from "../../shared/ui/Tile.tsx";
import { Button } from "../../shared/ui/Button.tsx";

interface DeviceDetailsProps {
  device: Device;
  role: DeviceRole;
  own: boolean;
  onClose: () => void;
}

function Value({ row }: { row: DetailRow }): ReactNode {
  if (row.copy) return <DevId id={row.value} className="dev-fact-id" />;
  return (
    <>
      {row.appBundleId !== undefined && <AppIcon bundleId={row.appBundleId} version={null} />}
      <span className="dev-fact-text" data-warn={row.warn === true}>
        {row.value}
      </span>
    </>
  );
}

function Sections({ sections, titleClass }: { sections: DetailSection[]; titleClass: string }): ReactNode {
  return sections.map((section) => (
    <section key={section.id} className="dev-section" aria-labelledby={`detail-${section.id}`}>
      <h3 className={titleClass} id={`detail-${section.id}`}>
        {section.title}
      </h3>
      <dl className="dev-facts">
        {section.rows.map((row) => (
          <div key={row.label} className="dev-fact">
            <dt className="caption">{row.label}</dt>
            <dd>
              <Value row={row} />
            </dd>
          </div>
        ))}
      </dl>
    </section>
  ));
}

export function DeviceDetails({ device, role, own, onClose }: DeviceDetailsProps): ReactNode {
  const { state } = useCore();
  const { enabled } = useDevMode();
  const info = state.devices.info[device.uid];
  const note = absentNote(device, info);
  const sections = detailSections({ device, info, role, own, product: state.product, dev: enabled });
  return (
    <Dialog
      title={displayName(device)}
      onClose={onClose}
      footer={
        <Button autoFocus onClick={onClose}>
          Close
        </Button>
      }
    >
      {note !== null && <p className="dev-note">{note}</p>}
      <Sections sections={sections} titleClass="dev-fact-title caption" />
    </Dialog>
  );
}

interface AsideProps {
  device: Device | null;
  role: DeviceRole;
  own: boolean;
  onEditIcon: () => void;
  onForget: () => void;
}

export function DeviceAside({ device, role, own, onEditIcon, onForget }: AsideProps): ReactNode {
  const { state, online, send } = useCore();
  const announce = useAnnounce();
  const { enabled } = useDevMode();
  if (device === null) {
    return (
      <aside className="aside-panel" aria-label="Device details">
        <p className="dev-aside-empty">Select a device to see its details.</p>
      </aside>
    );
  }
  const info = state.devices.info[device.uid];
  const note = absentNote(device, info);
  const bluetooth = info?.bluetooth ?? null;
  const batteries = bluetooth === null ? [] : batteryParts(bluetooth.battery);
  const model = (bluetooth !== null ? bluetoothModel(bluetooth) : null) ?? info?.manufacturer ?? transportLabel(own ? "virtual" : device.transport);
  const sections = detailSections({ device, info, role, own, product: state.product, dev: enabled })
    .map((section) => ({ ...section, rows: section.rows.filter((r) => r.label !== "Name" && !r.label.startsWith("Battery")) }))
    .filter((section) => section.rows.length > 0);
  const name = displayName(device);

  return (
    <aside className="aside-panel" aria-label="Device details">
      <div className="dev-aside-head">
        <Tile glyph={deviceIcon(device, role, state.devices.icons)} size="lg" />
        <div className="dev-aside-title">
          <h2 className="g-h2">{name}</h2>
          {model !== "" && <p className="dev-aside-model">{model}</p>}
        </div>
      </div>
      {note !== null && <p className="dev-note">{note}</p>}
      {batteries.length > 0 && (
        <div className="dev-batteries">
          {batteries.map((b) => (
            <div key={b.label} className="dev-battery-cell">
              <span className="caption">{batteryName(b)}</span>
              <span className="dev-percent" data-low={b.low}>
                {b.percent}%
              </span>
              <div
                className={`g-progress${b.low ? " g-progress--warning" : ""}`}
                role="progressbar"
                aria-label={`${batteryName(b)} battery`}
                aria-valuemin={0}
                aria-valuemax={100}
                aria-valuenow={b.percent}
              >
                <div className="g-progress-bar" style={{ width: `${b.percent}%` }} />
              </div>
            </div>
          ))}
        </div>
      )}
      <Sections sections={sections} titleClass="dev-fact-title caption" />
      {!own && (
        <div className="dev-aside-actions">
          <Button icon="edit" disabled={!online} onClick={onEditIcon}>
            Edit icon
          </Button>
          {canForget(device) && (
            <Button
              variant="ghost"
              disabled={!online}
              onClick={() => {
                void send({ type: "forgetDevice", role, uid: device.uid });
                announce(`${displayName(device)} forgotten`);
                onForget();
              }}
            >
              Forget
            </Button>
          )}
        </div>
      )}
    </aside>
  );
}
