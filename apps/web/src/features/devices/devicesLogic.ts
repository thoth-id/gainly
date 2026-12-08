import { PRODUCT_NAME } from "../../generated/brand.ts";
import type { Device, DeviceInfo, IconId, OwnDevice } from "@app/client";

export type DeviceRole = "mic" | "personalOutput";

type DeviceGlyph = "mic" | "speaker" | "headphones";

// A remembered device saved before names were kept has its uid as name.
export function displayName(device: Device): string {
  return device.name === device.uid || device.name.trim() === "" ? "Unknown device" : device.name;
}

// The list order is the priority; rows show it as 1-based ranks.
export function rankText(index: number): string {
  return String(index + 1).padStart(2, "0");
}

// Index for Move up (-1) or Move down (+1), or null at the end of the list.
export function stepIndex(count: number, index: number, step: -1 | 1): number | null {
  const to = index + step;
  return to < 0 || to >= count ? null : to;
}

export function canForget(device: Device): boolean {
  return !device.present;
}

export function canConnect(device: Device, info: DeviceInfo | undefined): boolean {
  return !device.present && info?.bluetooth != null;
}

// "not connected" for a paired Bluetooth device, "not found" for the rest.
export function absentNote(info: DeviceInfo | undefined): string {
  return info?.bluetooth != null ? "not connected" : "not found";
}

// A connected Bluetooth mic that is not in use waits for a manual pick (ADR-0023).
export function manualMicNote(device: Device, role: DeviceRole, used: boolean): string | undefined {
  return role === "mic" && device.present && !used && device.transport === "bluetooth" ? "Bluetooth mic: choose Use as Mic input to switch to it" : undefined;
}

export type ConnectState = "idle" | "connecting" | "failed";

export function connectLabel(state: ConnectState): string {
  if (state === "connecting") return "Connecting...";
  return state === "failed" ? "Retry" : "Connect";
}

export function deviceGlyph(device: Device | null, role: DeviceRole): DeviceGlyph {
  if (role === "mic") return "mic";
  if (device !== null && (device.transport === "bluetooth" || /headphone|airpods|buds/i.test(device.name))) return "headphones";
  return "speaker";
}

export function deviceIcon(device: Device | null, role: DeviceRole, chosen: Readonly<Record<string, IconId | undefined>>): IconId {
  return (device !== null ? chosen[device.uid] : undefined) ?? deviceGlyph(device, role);
}

export function isSelected(device: Device, selectedUid: string | null): boolean {
  return device.uid === selectedUid;
}

export function findDevice(devices: readonly Device[], uid: string | null): Device | null {
  return uid === null ? null : (devices.find((d) => d.uid === uid) ?? null);
}

export const OWN_DEVICE_HINT = `Created by ${PRODUCT_NAME}. Pick it in other apps; ${PRODUCT_NAME} cannot use it here.`;

// An own input is a device other apps record from, so it sits with the inputs.
export function ownDevicesFor(own: readonly OwnDevice[], role: DeviceRole): OwnDevice[] {
  const direction = role === "mic" ? "input" : "output";
  return own.filter((d) => d.direction === direction);
}
