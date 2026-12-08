import { Icon, type IconName } from "../../shared/ui/Icon.tsx";
import { useId, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { useAnnounce } from "../../shared/announce.tsx";
import { GLYPH_ICON } from "@app/client";
import { useCore } from "../../core/core.tsx";
import {
  OWN_DEVICE_HINT,
  deviceGlyph,
  deviceIcon,
  displayName,
  findDevice,
  isSelected,
  absentNote,
  manualMicNote,
  canConnect,
  canForget,
  connectLabel,
  ownDevicesFor,
  rankText,
  stepIndex,
  type ConnectState,
  type DeviceRole,
} from "./devicesLogic.ts";
import { summaryParts, batteryText, transportBadge, transportLabel, type SummaryPart, type TransportBadge } from "./deviceInfoLogic.ts";
import { MIX_META } from "../../shared/mixMeta.ts";
import type { Device, OwnDevice } from "@app/client";
import { plural } from "../../shared/format.ts";
import { movedText, reorderMenuItems } from "../../shared/reorderLogic.ts";
import { useReorder } from "../../shared/hooks/useReorder.ts";
import { useIdItems, useRowMenu } from "../../shared/devMode.tsx";
import { AppIcon } from "../../shared/ui/AppIcon.tsx";
import { DeviceAside, DeviceDetails } from "./DeviceDetails.tsx";
import { DiscordPanel } from "../discord/DiscordPanel.tsx";
import { BADGE_GLYPH, ICON_LG, ICON_MD } from "../../shared/sizes.ts";
import { EditDialog } from "../../shared/ui/EditDialog.tsx";
import { Glyph } from "../../shared/ui/IconMark.tsx";
import { Menu, useContextMenu, type MenuItem } from "../../shared/ui/Menu.tsx";
import { ReorderGrip } from "../../shared/ui/ReorderGrip.tsx";
import { Badge } from "../../shared/ui/Badge.tsx";
import { Button } from "../../shared/ui/Button.tsx";



const GROUP_TITLE: Record<DeviceRole, string> = { mic: "Inputs", personalOutput: "Outputs" };

const ACTIVE_TEXT: Record<DeviceRole, string> = { mic: "the Mic input", personalOutput: `the ${MIX_META.personal.label} output` };

const USE_LABEL: Record<DeviceRole, string> = { mic: "Use as Mic input", personalOutput: `Use for ${MIX_META.personal.label} output` };

/** The aside sits beside the lists from this width of the page body; below it, Details opens a dialog. */
const ASIDE_MIN_WIDTH = 880;

/** Icon per transport. DisplayPort and FireWire have no icon of their own, so they use the cable and the plug. */
const BADGE_ICON: Record<TransportBadge, IconName> = {
  builtin: "laptop_mac",
  usb: "usb",
  bluetooth: "bluetooth",
  hdmi: "desktop_windows",
  displayport: "cable",
  airplay: "airplay",
  virtual: "inventory_2",
  aggregate: "layers",
  continuity: "mobile_2",
  thunderbolt: "bolt",
  pci: "memory",
  firewire: "power",
  avb: "lan",
};

function DeviceMark({ device, role, size = ICON_LG }: { device: Device | null; role: DeviceRole; size?: number }): ReactNode {
  const { state } = useCore();
  const transport = device === null ? null : transportBadge(device.transport);
  const glyph = deviceIcon(device, role, state.devices.icons);
  const picked = device !== null && state.devices.icons[device.uid] !== undefined;
  const main = transport === null || picked ? <Glyph glyph={glyph} size={size} /> : <Icon name={BADGE_ICON[transport]} size={size} />;
  const badge = transport === null ? null : picked ? <Icon name={BADGE_ICON[transport]} size={BADGE_GLYPH} /> : <Glyph glyph={glyph} size={BADGE_GLYPH} />;
  return (
    <span className="dev-mark" aria-hidden="true">
      {main}
      {badge !== null && <span className="dev-badge">{badge}</span>}
    </span>
  );
}

function DeviceSummary({ parts }: { parts: SummaryPart[] }): ReactNode {
  if (parts.length === 0) return null;
  return (
    <span className="dev-sub">
      {parts.map((part, i) => (
        <span key={i} className="dev-sub-part">
          {part.kind === "text" && part.text}
          {part.kind === "creator" && (
            <>
              {part.appBundleId !== null && <AppIcon bundleId={part.appBundleId} version={null} />}
              <span className="dev-sub-text">{part.text}</span>
            </>
          )}
          {part.kind === "battery" && <BatteryParts parts={part.parts} />}
        </span>
      ))}
    </span>
  );
}

function BatteryParts({ parts }: { parts: Extract<SummaryPart, { kind: "battery" }>["parts"] }): ReactNode {
  const low = parts.some((p) => p.low);
  return (
    <>
      <Icon name={low ? "battery_alert" : "battery_full"} className="dev-battery-icon" />
      {parts.map((p) => (
        <span key={p.label} className="dev-battery" data-low={p.low}>
          {batteryText(p)}
        </span>
      ))}
    </>
  );
}

/** Asks the core to connect a paired Bluetooth device; the answer comes when the connection ends. */
function ConnectButton({ uid, name }: { uid: string; name: string }): ReactNode {
  const { online, send } = useCore();
  const announce = useAnnounce();
  const [attempt, setAttempt] = useState<ConnectState>("idle");
  const connect = async (): Promise<void> => {
    setAttempt("connecting");
    const result = await send({ type: "connectDevice", uid });
    setAttempt(result.ok ? "idle" : "failed");
    announce(result.ok ? `${name} connected` : `Could not connect ${name}`);
  };
  return (
    <Button size="sm" icon="bluetooth" disabled={!online || attempt === "connecting"} aria-label={`${connectLabel(attempt)} ${name}`} onClick={() => void connect()}>
      {connectLabel(attempt)}
    </Button>
  );
}

interface ItemProps {
  role: DeviceRole;
  device: Device;
  index: number;
  count: number;
  selectedUid: string | null;
  picked: boolean;
  reorder: ReturnType<typeof useReorder>;
  onPick: (device: Device) => void;
  onEditIcon: (device: Device) => void;
}

function DeviceItem({ role, device, index, count, selectedUid, picked, reorder, onPick, onEditIcon }: ItemProps): ReactNode {
  const { online, send, state } = useCore();
  const announce = useAnnounce();
  const used = isSelected(device, selectedUid);
  const name = displayName(device);
  const info = state.devices.info[device.uid];
  const summary = summaryParts({ device, info, role, own: false, product: state.product });
  const parts: SummaryPart[] = device.present ? summary : [...summary, { kind: "text", text: absentNote(info) }];
  const up = stepIndex(count, index, -1);
  const down = stepIndex(count, index, 1);
  const move = (to: number): void => {
    void send({ type: "moveDevice", role, uid: device.uid, index: to });
    announce(movedText(name, to, count));
  };
  const items: MenuItem[] = [
    {
      label: USE_LABEL[role],
      icon: GLYPH_ICON[deviceGlyph(device, role)],
      disabled: used || !device.present,
      onSelect: () => {
        void send({ type: "selectDevice", role, uid: device.uid });
        announce(`${name} is now ${ACTIVE_TEXT[role]}, position 1 of ${count}`);
      },
    },
    { label: "Details", icon: "info", onSelect: () => onPick(device) },
    { label: "Edit icon", icon: "edit", onSelect: () => onEditIcon(device) },
    { kind: "separator" },
    ...reorderMenuItems(up, down, move, "stack"),
  ];
  if (canForget(device)) {
    items.push({ kind: "separator" }, {
      label: "Forget",
      icon: "delete",
      danger: true,
      onSelect: () => {
        void send({ type: "forgetDevice", role, uid: device.uid });
        announce(`${name} forgotten`);
      },
    });
  }
  const context = useRowMenu(name, items, device.uid);
  return (
    <li
      className="dev"
      title={device.present ? manualMicNote(device, role, used) : absentNote(info)}
      data-selected={picked}
      data-absent={!device.present}
      {...reorder.itemAttrs(index)}
      {...context.props}
    >
      <ReorderGrip name={name} props={reorder.gripProps(index)} />
      <span className="dev-rank" aria-hidden="true">
        {rankText(index)}
      </span>
      <DeviceMark device={device} role={role} />
      <span className="dev-text">
        <button type="button" className="dev-name" aria-pressed={picked} title={`${name}: details`} onClick={() => onPick(device)}>
          {name}
        </button>
        <DeviceSummary parts={parts} />
        <span className="sr-only">{transportLabel(device.transport)}</span>
      </span>
      {used && (
        <Badge tone="success" dot>
          In use
        </Badge>
      )}
      {device.isVirtual && <Badge>Virtual</Badge>}
      {canConnect(device, info) && <ConnectButton uid={device.uid} name={name} />}
      <Menu label={`Options for ${name}, position ${index + 1} of ${count}`} items={items} disabled={!online} />
      {context.element}
    </li>
  );
}

/** The own device as a plain device, which is what the details read. */
function ownAsDevice(device: OwnDevice): Device {
  return { uid: device.uid, name: device.name, transport: "virtual", isVirtual: true, present: device.present };
}

function OwnDeviceItem({ device, role, picked, onPick }: { device: OwnDevice; role: DeviceRole; picked: boolean; onPick: (device: Device) => void }): ReactNode {
  const { state } = useCore();
  const plain = ownAsDevice(device);
  const summary = summaryParts({ device: plain, info: state.devices.info[device.uid], role, own: true, product: state.product });
  const context = useContextMenu(`Actions for ${device.name}`, useIdItems(device.uid, false));
  return (
    <li className="dev dev-own" data-selected={picked} data-absent={!device.present} title={OWN_DEVICE_HINT} {...context.props}>
      <span className="dev-lock">
        <Icon name="lock" />
      </span>
      <DeviceMark device={plain} role={role} />
      <span className="dev-text">
        <button type="button" className="dev-name" aria-pressed={picked} onClick={() => onPick(plain)}>
          {device.name}
        </button>
        <DeviceSummary parts={summary} />
        <span className="sr-only">{transportLabel(plain.transport)}</span>
        {!device.present && <span className="sr-only">not found</span>}
      </span>
      <Badge>{state.product}</Badge>
      <span className="sr-only">{OWN_DEVICE_HINT}</span>
      {context.element}
    </li>
  );
}

interface Picked {
  role: DeviceRole;
  uid: string;
  own: boolean;
}

interface GroupProps {
  role: DeviceRole;
  devices: Device[];
  own: OwnDevice[];
  selectedUid: string | null;
  picked: Picked | null;
  onPick: (role: DeviceRole, device: Device, own: boolean) => void;
  onEditIcon: (role: DeviceRole, device: Device) => void;
}

function DeviceGroup({ role, devices, own, selectedUid, picked, onPick, onEditIcon }: GroupProps): ReactNode {
  const titleId = useId();
  const { online, send, state } = useCore();
  const reorder = useReorder({
    count: devices.length,
    axis: "y",
    disabled: !online,
    name: (i) => (devices[i] ? displayName(devices[i]) : "Device"),
    onMove: (from, to) => {
      const device = devices[from];
      if (device) void send({ type: "moveDevice", role, uid: device.uid, index: to });
    },
  });
  const title = GROUP_TITLE[role];
  const isPicked = (uid: string, isOwn: boolean): boolean => picked !== null && picked.role === role && picked.uid === uid && picked.own === isOwn;

  return (
    <section className="dev-group" aria-labelledby={titleId}>
      <div className="dev-group-head">
        <Icon name={role === "mic" ? "mic" : "headphones"} size={ICON_MD} />
        <h2 className="g-h3" id={titleId}>
          {title}
        </h2>
        <span className="caption">{plural(devices.length, "device")}</span>
      </div>
      {devices.length === 0 ? (
        <p className="dev-empty">No devices found</p>
      ) : (
        <ul ref={reorder.listRef} aria-label={`${title} by priority`}>
          {devices.map((d, i) => (
            <DeviceItem
              key={d.uid}
              role={role}
              device={d}
              index={i}
              count={devices.length}
              selectedUid={selectedUid}
              picked={isPicked(d.uid, false)}
              reorder={reorder}
              onPick={(device) => onPick(role, device, false)}
              onEditIcon={(device) => onEditIcon(role, device)}
            />
          ))}
        </ul>
      )}
      {own.length > 0 && (
        <>
          <p className="dev-caption caption">Created by {state.product}, for other apps</p>
          <ul aria-label={`${title} created by ${state.product}`}>
            {own.map((d) => (
              <OwnDeviceItem key={d.uid} device={d} role={role} picked={isPicked(d.uid, true)} onPick={(plain) => onPick(role, plain, true)} />
            ))}
          </ul>
        </>
      )}
    </section>
  );
}

function DeviceIconDialog({ device, role, onClose }: { device: Device; role: DeviceRole; onClose: () => void }): ReactNode {
  const { send, state } = useCore();
  const chosen = state.devices.icons[device.uid] ?? null;
  return (
    <EditDialog
      name={displayName(device)}
      nameEditable={false}
      defaultIconLabel="Automatic icon"
      appearance={{ icon: chosen, color: null }}
      fallback={deviceGlyph(device, role)}
      onSave={(changes) => {
        if (changes.appearance !== null) void send({ type: "setDeviceIcon", uid: device.uid, icon: changes.appearance.icon });
      }}
      onReset={() => void send({ type: "setDeviceIcon", uid: device.uid, icon: null })}
      onClose={onClose}
    />
  );
}

function listOf(state: { devices: { inputs: Device[]; outputs: Device[] } }, role: DeviceRole): Device[] {
  return role === "mic" ? state.devices.inputs : state.devices.outputs;
}

export function DevicesPanel(): ReactNode {
  const { state } = useCore();
  const frame = useRef<HTMLDivElement>(null);
  const [wide, setWide] = useState(false);
  const [picked, setPicked] = useState<Picked | null>(null);
  const [dialog, setDialog] = useState(false);
  const [iconOf, setIconOf] = useState<Picked | null>(null);

  useLayoutEffect(() => {
    const el = frame.current;
    if (!el) return;
    const measure = (): void => setWide(el.clientWidth >= ASIDE_MIN_WIDTH);
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  const pick = (role: DeviceRole, device: Device, own: boolean): void => {
    setPicked({ role, uid: device.uid, own });
    setDialog(!wide);
  };
  const shown =
    picked === null ? null : picked.own ? (state.devices.own.map(ownAsDevice).find((d) => d.uid === picked.uid) ?? null) : findDevice(listOf(state, picked.role), picked.uid);
  const iconDevice = iconOf === null ? null : findDevice(listOf(state, iconOf.role), iconOf.uid);

  return (
    <div className="devices-frame" ref={frame} data-wide={wide}>
      <div className="frame dev-layout">
        <div className="dev-groups">
          <DeviceGroup
            role="mic"
            devices={state.devices.inputs}
            own={ownDevicesFor(state.devices.own, "mic")}
            selectedUid={state.selection.micUid}
            picked={picked}
            onPick={pick}
            onEditIcon={(role, device) => setIconOf({ role, uid: device.uid, own: false })}
          />
          <DeviceGroup
            role="personalOutput"
            devices={state.devices.outputs}
            own={ownDevicesFor(state.devices.own, "personalOutput")}
            selectedUid={state.selection.personalOutputUid}
            picked={picked}
            onPick={pick}
            onEditIcon={(role, device) => setIconOf({ role, uid: device.uid, own: false })}
          />
        </div>
        {wide && <DeviceAside device={shown} role={picked?.role ?? "mic"} own={picked?.own ?? false} onEditIcon={() => picked !== null && setIconOf(picked)} onForget={() => setPicked(null)} />}
      </div>
      <DiscordPanel />
      {iconOf !== null && iconDevice !== null && <DeviceIconDialog device={iconDevice} role={iconOf.role} onClose={() => setIconOf(null)} />}
      {!wide && dialog && picked !== null && shown !== null && <DeviceDetails device={shown} role={picked.role} own={picked.own} onClose={() => setDialog(false)} />}
    </div>
  );
}
