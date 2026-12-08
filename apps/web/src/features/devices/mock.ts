import { ICON_ORDER, type Device, type DeviceInfo, type DeviceSide } from "@app/client";
import { MIC_UID, OUTPUT_UID, PRODUCT_NAME, STREAM_UID } from "../../generated/brand.ts";
import { fail, ok, type Outcome } from "../../mock/outcome.ts";
import type { MockFeature } from "../../mock/types.ts";
import type { State } from "@app/client";

const AIRPODS_IN = "0A-1B-2C-3D-4E-51:input";
const AIRPODS_OUT = "0A-1B-2C-3D-4E-51:output";

const side = (channels: number, latencyMs: number, over: Partial<DeviceSide> = {}): DeviceSide => ({ channels, latencyMs, volumeControl: false, muteControl: false, dataSource: null, ...over });

const WAVE_LINK = { driverBundleId: "com.elgato.WaveLink3VirtualAudio", driverName: "WaveLink3VirtualAudio", appBundleId: "com.elgato.WaveLink3", appName: "Elgato Wave Link" };

const NO_BATTERY = { left: null, right: null, case: null, single: null };

function deviceInfo(): Record<string, DeviceInfo> {
  const base: DeviceInfo = {
    manufacturer: null,
    modelUid: null,
    sampleRate: 48000,
    sampleRates: [48000],
    bufferFrames: 512,
    clockDomain: 0,
    input: null,
    output: null,
    creator: null,
    bluetooth: null,
  };
  const wave = (uid: string): DeviceInfo => ({ ...base, manufacturer: "Corsair Memory, Inc.", modelUid: `${uid}IN`, input: side(2, 10.7), creator: WAVE_LINK });
  return {
    "mic-wave3": { ...base, manufacturer: "Elgato", modelUid: "Wave:3", sampleRates: [44100, 48000, 96000], input: side(2, 13.4, { volumeControl: true, muteControl: true }) },
    [AIRPODS_IN]: {
      ...base,
      manufacturer: "Apple Inc.",
      modelUid: "2014 4c",
      sampleRate: 24000,
      sampleRates: [24000],
      bufferFrames: 480,
      input: side(1, 30, { volumeControl: true, muteControl: true }),
      bluetooth: {
        address: "0A:1B:2C:3D:4E:51",
        productId: "0x2014",
        vendorId: "0x004C",
        model: "AirPods Pro (2nd generation)",
        firmware: "9B47",
        kind: "Headphones",
        connected: true,
        battery: { left: 17, right: 75, case: 100, single: null },
      },
    },
    [AIRPODS_OUT]: {
      ...base,
      manufacturer: "Apple Inc.",
      modelUid: "2014 4c",
      sampleRates: [24000, 48000],
      output: side(2, 170.7, { volumeControl: true, muteControl: true }),
      bluetooth: {
        address: "0A:1B:2C:3D:4E:51",
        productId: "0x2014",
        vendorId: "0x004C",
        model: "AirPods Pro (2nd generation)",
        firmware: "9B47",
        kind: "Headphones",
        connected: true,
        battery: { left: 17, right: 75, case: 100, single: null },
      },
    },
    "mic-builtin": { ...base, manufacturer: "Apple Inc.", modelUid: "Digital Mic", sampleRate: 44100, sampleRates: [44100, 48000], input: side(1, 4.5, { volumeControl: true, muteControl: true, dataSource: "MacBook Pro Microphone" }), clockDomain: 1835100526 },
    "mic-old": { ...base, manufacturer: "Generic", modelUid: "USB Mic", sampleRates: [44100, 48000], input: side(1, 14.2) },
    "mic-wavelink-chat": wave("Elgato Wave Link Chat Mix"),
    "mic-wavelink-stream": wave("Elgato Wave Link Stream Mix"),
    "out-headphones": { ...base, manufacturer: "Elgato", modelUid: "Wave:3", sampleRates: [44100, 48000, 96000], output: side(2, 13.4, { volumeControl: true, muteControl: true, dataSource: "Headphones" }) },
    "out-speakers": { ...base, manufacturer: "Apple Inc.", modelUid: "Speaker", sampleRates: [44100, 48000], output: side(2, 13.6, { volumeControl: true, muteControl: true, dataSource: "MacBook Pro Speakers" }), clockDomain: 1835100526 },
    "out-pods-old": {
      ...base,
      manufacturer: "Apple Inc.",
      modelUid: "200f 4c",
      sampleRates: [24000, 48000],
      output: side(2, 170.7, { volumeControl: true, muteControl: true }),
      bluetooth: { address: "0A:1B:2C:3D:4E:52", productId: "0x200F", vendorId: "0x004C", model: "AirPods (2nd generation)", firmware: "6F21", kind: "Headphones", connected: false, battery: NO_BATTERY },
    },
    "out-loopback": { ...base, manufacturer: "Rogue Amoeba", modelUid: "Loopback", output: side(2, 10.7) },
    [MIC_UID]: { ...base, manufacturer: PRODUCT_NAME, modelUid: "libaspl", clockDomain: 1836610096, input: side(2, 1.3) },
    [STREAM_UID]: { ...base, manufacturer: PRODUCT_NAME, modelUid: "libaspl", clockDomain: 1836610096, input: side(2, 1.3) },
    [OUTPUT_UID]: { ...base, manufacturer: PRODUCT_NAME, modelUid: "libaspl", clockDomain: 1836610096, output: side(2, 1.3) },
  };
}

const ownError = (s: State, uid: string): Outcome | null =>
  s.devices.own.some((d) => d.uid === uid) ? fail(`${uid} is a ${PRODUCT_NAME} device and cannot be used as an input or output`) : null;

function deviceList(s: State, role: "mic" | "personalOutput"): Device[] {
  return role === "mic" ? s.devices.inputs : s.devices.outputs;
}

// The active device is the first present one in the priority list.
function deriveSelection(s: State, role: "mic" | "personalOutput"): void {
  const uid = deviceList(s, role).find((d) => d.present)?.uid ?? null;
  if (role === "mic") s.selection.micUid = uid;
  else {
    s.selection.personalOutputUid = uid;
    s.mixes.find((m) => m.id === "personal")!.destination = s.devices.outputs.find((d) => d.uid === uid)?.name ?? "";
  }
}

export const devicesMock: MockFeature = {
  initial: () => ({
    devices: {
      inputs: [
        { uid: "mic-wave3", name: "Elgato Wave:3", transport: "usb", isVirtual: false, present: true },
        { uid: AIRPODS_IN, name: "Sam\u2019s AirPods", transport: "bluetooth", isVirtual: false, present: true },
        { uid: "mic-builtin", name: "MacBook Pro Microphone", transport: "builtin", isVirtual: false, present: true },
        { uid: "mic-iphone", name: "iPhone Microphone", transport: "continuity", isVirtual: false, present: true },
        { uid: "mic-dock", name: "Dock Audio", transport: "thunderbolt", isVirtual: false, present: true },
        { uid: "mic-old", name: "Old USB Mic", transport: "usb", isVirtual: false, present: false },
        { uid: "mic-wavelink-chat", name: "Elgato Wave Link Chat Mix", transport: "virtual", isVirtual: true, present: true },
        { uid: "mic-wavelink-stream", name: "Elgato Wave Link Stream Mix", transport: "virtual", isVirtual: true, present: true },
      ],
      outputs: [
        { uid: AIRPODS_OUT, name: "Sam\u2019s AirPods", transport: "bluetooth", isVirtual: false, present: true },
        { uid: "out-headphones", name: "Headphones", transport: "usb", isVirtual: false, present: true },
        { uid: "out-speakers", name: "MacBook Pro Speakers", transport: "builtin", isVirtual: false, present: true },
        { uid: "out-monitor", name: "Desk Monitor", transport: "displayport", isVirtual: false, present: true },
        { uid: "out-tv", name: "Living Room TV", transport: "hdmi", isVirtual: false, present: true },
        { uid: "out-homepod", name: "AirPlay", transport: "airplay", isVirtual: false, present: true },
        { uid: "out-interface", name: "Studio Interface", transport: "firewire", isVirtual: false, present: true },
        { uid: "out-card", name: "PCIe Sound Card", transport: "pci", isVirtual: false, present: true },
        { uid: "out-avb", name: "AVB Stage Box", transport: "avb", isVirtual: false, present: false },
        { uid: "out-multi", name: "Multi-Output Device", transport: "aggregate", isVirtual: true, present: true },
        { uid: "out-mystery", name: "Mystery Device", transport: "other", isVirtual: false, present: true },
        { uid: "out-pods-old", name: "Sam\u2019s AirPods", transport: "bluetooth", isVirtual: false, present: false },
        { uid: "out-loopback", name: "Loopback Audio", transport: "virtual", isVirtual: true, present: true },
      ],
      own: [
        { uid: MIC_UID, name: "Virtual Chat", direction: "input", present: true },
        { uid: STREAM_UID, name: "Virtual Stream", direction: "input", present: true },
        { uid: OUTPUT_UID, name: "Virtual Output", direction: "output", present: true },
      ],
      info: deviceInfo(),
      icons: {},
    },
    selection: { micUid: "mic-wave3", personalOutputUid: "out-headphones" },
  }),
  apply(s, c) {
    switch (c.type) {
    case "selectDevice": {
      const own = ownError(s, c.uid);
      if (own) return own;
      const list = deviceList(s, c.role);
      const from = list.findIndex((d) => d.uid === c.uid && d.present);
      if (from < 0) return fail("device not found");
      list.unshift(...list.splice(from, 1));
      deriveSelection(s, c.role);
      return ok;
    }
    case "moveDevice": {
      const own = ownError(s, c.uid);
      if (own) return own;
      const list = deviceList(s, c.role);
      const from = list.findIndex((d) => d.uid === c.uid);
      if (from < 0) return fail("device not found");
      if (c.index < 0 || c.index >= list.length) return fail("index is out of range");
      list.splice(c.index, 0, ...list.splice(from, 1));
      deriveSelection(s, c.role);
      return ok;
    }
    case "forgetDevice": {
      const own = ownError(s, c.uid);
      if (own) return own;
      const list = deviceList(s, c.role);
      const at = list.findIndex((d) => d.uid === c.uid);
      if (at < 0) return fail("device not found");
      if (list[at]!.present) return fail("device is connected");
      list.splice(at, 1);
      if (![...s.devices.inputs, ...s.devices.outputs].some((d) => d.uid === c.uid)) delete s.devices.icons[c.uid];
      deriveSelection(s, c.role);
      return ok;
    }
    case "connectDevice": {
      const own = ownError(s, c.uid);
      if (own) return own;
      const listed = [...s.devices.inputs, ...s.devices.outputs].filter((d) => d.uid === c.uid);
      if (listed.length === 0) return fail(`device not found: ${c.uid}`);
      if (listed.some((d) => d.present)) return fail(`device is connected: ${c.uid}`);
      if (!s.devices.info[c.uid]?.bluetooth) return fail(`not a paired Bluetooth device: ${c.uid}`);
      for (const d of listed) d.present = true;
      deriveSelection(s, "mic");
      deriveSelection(s, "personalOutput");
      return ok;
    }
    case "setDeviceIcon": {
      const own = ownError(s, c.uid);
      if (own) return own;
      if (![...s.devices.inputs, ...s.devices.outputs].some((d) => d.uid === c.uid)) return fail(`device not found: ${c.uid}`);
      if (c.icon !== null && !ICON_ORDER.includes(c.icon)) return fail(`unknown icon: ${c.icon}`);
      if (c.icon === null) delete s.devices.icons[c.uid];
      else s.devices.icons[c.uid] = c.icon;
      return ok;
    }
      default:
        return null;
    }
  },
};
