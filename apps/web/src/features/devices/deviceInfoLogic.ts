import type { DeviceRole } from "./devicesLogic.ts";
import { formatKilohertz, formatMs } from "../../shared/format.ts";
import type { BluetoothBattery, BluetoothInfo, Device, DeviceInfo, DeviceSide } from "@app/client";

/** A battery at or under this percent shows in the warning color. */
const LOW_BATTERY = 20;

const APPLE_VENDOR = "0x004C";

const TRANSPORT_LABEL: Record<string, string> = {
  builtin: "Built-in",
  "built-in": "Built-in",
  usb: "USB",
  bluetooth: "Bluetooth",
  hdmi: "HDMI",
  displayport: "DisplayPort",
  airplay: "AirPlay",
  virtual: "Virtual",
  aggregate: "Aggregate",
  continuity: "iPhone (Continuity)",
  thunderbolt: "Thunderbolt",
  pci: "PCI",
  firewire: "FireWire",
  avb: "AVB",
};

/** Empty for a transport the core could not name. */
export function transportLabel(transport: string): string {
  return TRANSPORT_LABEL[transport] ?? "";
}

const BADGES = ["builtin", "usb", "bluetooth", "hdmi", "displayport", "airplay", "virtual", "aggregate", "continuity", "thunderbolt", "pci", "firewire", "avb"] as const;

export type TransportBadge = (typeof BADGES)[number];

/** The badge for a transport; none for "other" and for names the core never sends. */
export function transportBadge(transport: string): TransportBadge | null {
  const name = transport === "built-in" ? "builtin" : transport;
  return BADGES.find((badge) => badge === name) ?? null;
}

function channelsText(channels: number, side: "input" | "output"): string {
  return `${channels} ${side === "input" ? "in" : "out"}`;
}

function sideName(role: DeviceRole): "input" | "output" {
  return role === "mic" ? "input" : "output";
}

function sideOf(info: DeviceInfo | undefined, role: DeviceRole): DeviceSide | null {
  if (info === undefined) return null;
  return role === "mic" ? info.input : info.output;
}

/** The marketing name, or "Apple product 0x2030" for an Apple device the core does not know. */
export function bluetoothModel(bluetooth: BluetoothInfo): string | null {
  if (bluetooth.model !== null) return bluetooth.model;
  return bluetooth.vendorId === APPLE_VENDOR && bluetooth.productId !== null ? `Apple product ${bluetooth.productId}` : null;
}

interface BatteryPart {
  /** "L", "R" or "Case"; empty for a device with one battery. */
  label: string;
  percent: number;
  low: boolean;
}

export function batteryParts(battery: BluetoothBattery): BatteryPart[] {
  const entries: [string, number | null][] = [
    ["L", battery.left],
    ["R", battery.right],
    ["Case", battery.case],
    ["", battery.single],
  ];
  return entries.flatMap(([label, percent]) => (percent === null ? [] : [{ label, percent, low: percent <= LOW_BATTERY }]));
}

export function batteryName(part: BatteryPart): string {
  const names: Record<string, string> = { L: "Left", R: "Right", Case: "Case" };
  return names[part.label] ?? "Battery";
}

export function batteryText(part: BatteryPart): string {
  return part.label === "" ? `${part.percent}%` : `${part.label} ${part.percent}%`;
}

export type SummaryPart =
  | { kind: "text"; text: string }
  | { kind: "battery"; parts: BatteryPart[] }
  | { kind: "creator"; text: string; appBundleId: string | null };

interface SummaryInput {
  device: Device;
  info: DeviceInfo | undefined;
  role: DeviceRole;
  own: boolean;
  product: string;
}

export function summaryParts({ device, info, role, own, product }: SummaryInput): SummaryPart[] {
  const parts: SummaryPart[] = [];
  const text = (value: string): void => {
    if (value !== "") parts.push({ kind: "text", text: value });
  };
  const side = sideOf(info, role);
  const rate = info?.sampleRate ? formatKilohertz(info.sampleRate) : "";
  if (own) {
    parts.push({ kind: "creator", text: `Created by ${product}`, appBundleId: null });
    return parts;
  }
  if (info?.creator) {
    const creator = info.creator;
    const name = creator.appName ?? creator.driverName ?? creator.driverBundleId;
    parts.push({ kind: "creator", text: `Created by ${name}`, appBundleId: creator.appBundleId });
    return parts;
  }
  if (info?.bluetooth) {
    const bluetooth = info.bluetooth;
    text(bluetoothModel(bluetooth) ?? (bluetooth.kind ? `Bluetooth ${bluetooth.kind.toLowerCase()}` : "Bluetooth"));
    const battery = batteryParts(bluetooth.battery);
    if (battery.length > 0) parts.push({ kind: "battery", parts: battery });
    else text(rate);
    return parts;
  }
  text(transportLabel(device.transport));
  text(rate);
  if (side !== null) text(channelsText(side.channels, sideName(role)));
  return parts;
}

export function summaryText(parts: readonly SummaryPart[]): string {
  return parts
    .map((part) => {
      if (part.kind === "battery") return part.parts.map(batteryText).join(" ");
      return part.text;
    })
    .join(" · ");
}

export interface DetailRow {
  label: string;
  value: string;
  warn?: boolean;
  appBundleId?: string;
  copy?: boolean;
}

export interface DetailSection {
  id: "general" | "audio" | "bluetooth" | "virtual" | "ids";
  title: string;
  rows: DetailRow[];
}

interface DetailsInput extends SummaryInput {
  dev: boolean;
}

const yesNo = (value: boolean): string => (value ? "Yes" : "No");

export function framesMs(frames: number, rate: number | null): number | null {
  return rate === null || rate <= 0 ? null : (frames / rate) * 1000;
}

function rateList(rates: readonly number[]): string {
  if (rates.length === 0) return "";
  return `${rates.map((r) => Number((r / 1000).toFixed(1))).join(", ")} kHz`;
}

function generalSection({ device, info, own }: DetailsInput): DetailSection {
  const rows: DetailRow[] = [{ label: "Name", value: device.name }];
  if (info?.manufacturer) rows.push({ label: "Manufacturer", value: info.manufacturer });
  const model = info?.bluetooth ? bluetoothModel(info.bluetooth) : device.transport === "virtual" || own ? null : (info?.modelUid ?? null);
  if (model) rows.push({ label: "Model", value: model });
  const transport = transportLabel(own ? "virtual" : device.transport);
  if (transport !== "") rows.push({ label: "Transport", value: transport });
  rows.push({ label: "Status", value: device.present ? "Connected" : "Not found" });
  return { id: "general", title: "General", rows };
}

function audioSection({ info, role }: DetailsInput): DetailSection | null {
  if (info === undefined) return null;
  const side = sideOf(info, role);
  const rows: DetailRow[] = [];
  if (info.sampleRate !== null) rows.push({ label: "Sample rate", value: formatKilohertz(info.sampleRate) });
  if (info.sampleRates.length > 0) rows.push({ label: "Available rates", value: rateList(info.sampleRates) });
  if (side !== null) rows.push({ label: "Channels", value: channelsText(side.channels, sideName(role)) });
  if (side !== null) rows.push({ label: "Latency", value: formatMs(side.latencyMs) });
  if (info.bufferFrames !== null) {
    const ms = framesMs(info.bufferFrames, info.sampleRate);
    rows.push({ label: "Buffer", value: ms === null ? `${info.bufferFrames} frames` : `${info.bufferFrames} frames, ${formatMs(ms)}` });
  }
  if (side !== null) {
    rows.push({ label: "Volume control", value: yesNo(side.volumeControl) });
    rows.push({ label: "Mute control", value: yesNo(side.muteControl) });
    if (side.dataSource) rows.push({ label: "Data source", value: side.dataSource });
  }
  return rows.length === 0 ? null : { id: "audio", title: "Audio", rows };
}

function bluetoothSection({ info }: DetailsInput): DetailSection | null {
  const bluetooth = info?.bluetooth;
  if (!bluetooth) return null;
  const rows: DetailRow[] = [];
  const model = bluetoothModel(bluetooth);
  if (model) rows.push({ label: "Model", value: model });
  if (bluetooth.kind) rows.push({ label: "Kind", value: bluetooth.kind });
  if (bluetooth.firmware) rows.push({ label: "Firmware", value: bluetooth.firmware });
  const labels: Record<string, string> = { L: "Battery left", R: "Battery right", Case: "Battery case", "": "Battery" };
  for (const part of batteryParts(bluetooth.battery)) rows.push({ label: labels[part.label] ?? "Battery", value: `${part.percent}%`, warn: part.low });
  rows.push({ label: "Address", value: bluetooth.address });
  return { id: "bluetooth", title: "Bluetooth", rows };
}

function virtualSection({ info, own, product }: DetailsInput): DetailSection | null {
  if (own) return { id: "virtual", title: "Virtual", rows: [{ label: "Created by", value: product }] };
  const creator = info?.creator;
  if (!creator) return null;
  const rows: DetailRow[] = [];
  const app = creator.appName;
  rows.push(app ? { label: "Created by", value: app, ...(creator.appBundleId ? { appBundleId: creator.appBundleId } : {}) } : { label: "Created by", value: creator.driverName ?? creator.driverBundleId });
  if (app && creator.driverName) rows.push({ label: "Plug-in", value: creator.driverName });
  return { id: "virtual", title: "Virtual", rows };
}

function idsSection({ device, info }: DetailsInput): DetailSection {
  const rows: DetailRow[] = [{ label: "UID", value: device.uid, copy: true }];
  const add = (label: string, value: string | null | undefined): void => {
    if (value) rows.push({ label, value, copy: true });
  };
  add("Model UID", info?.modelUid);
  add("Product ID", info?.bluetooth?.productId);
  add("Vendor ID", info?.bluetooth?.vendorId);
  if (info) rows.push({ label: "Clock domain", value: String(info.clockDomain), copy: true });
  add("Plug-in ID", info?.creator?.driverBundleId);
  add("App ID", info?.creator?.appBundleId);
  return { id: "ids", title: "Identifiers", rows };
}

/** The dialog's sections, in order; sections with nothing to say are left out. */
export function detailSections(input: DetailsInput): DetailSection[] {
  const sections = [generalSection(input), audioSection(input), bluetoothSection(input), virtualSection(input)];
  if (input.dev) sections.push(idsSection(input));
  return sections.filter((section): section is DetailSection => section !== null);
}

export function absentNote(device: Device, info: DeviceInfo | undefined): string | null {
  if (device.present) return null;
  return info === undefined ? "Not connected. No other details are known." : "Not connected. These are the last known details.";
}
