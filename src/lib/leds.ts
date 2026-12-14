// Pure helpers that turn device + state into what the UI draws. Author: Adel Odeh (AO).
import { averageColor, scaleColor } from './color';
import type { Color, ColorSpec, Device, DeviceState, DeviceType } from './types.gen';
import { sceneLabel } from './scenes';

export const BLACK: Color = { r: 0, g: 0, b: 0 };

/** Brightness is a percentage, 0..100. */
export const MAX_BRIGHTNESS = 100;

export function specColors(spec: ColorSpec, count: number): Color[] {
  if ('Solid' in spec) return Array.from({ length: count }, () => spec.Solid);
  const list = spec.PerLed;
  if (list.length === 0) return Array.from({ length: count }, () => BLACK);
  return Array.from({ length: count }, (_, i) => list[Math.min(i, list.length - 1)]);
}

export function zoneLedCount(zone: { leds: unknown[] }): number {
  return Math.max(1, zone.leds.length);
}

/** Flat per-LED colors (unscaled by brightness), in zone order. */
export function allLedColors(device: Device, state: DeviceState | undefined): Color[] | null {
  if (!state || state.zones.length === 0) return null;
  const out: Color[] = [];
  for (const zone of device.zones) {
    const zs = state.zones.find((z) => z.zone === zone.id);
    const n = zoneLedCount(zone);
    if (!zs) {
      for (let i = 0; i < n; i++) out.push(BLACK);
    } else {
      out.push(...specColors(zs.color, n));
    }
  }
  return out;
}

/** A representative single color for a device or zone (unscaled). */
export function deviceColor(device: Device, state: DeviceState | undefined, zone: number | null = null): Color | null {
  if (!state) return null;
  const zs = zone === null ? state.zones[0] : state.zones.find((z) => z.zone === zone);
  if (!zs) return null;
  if ('Solid' in zs.color) return zs.color.Solid;
  const list = zs.color.PerLed;
  return list.length ? averageColor(list) : null;
}

export function modeName(device: Device, state: DeviceState | undefined): string | null {
  const idx = state?.mode ?? device.active_mode;
  if (idx === null || idx === undefined) return null;
  return device.modes.find((m) => m.index === idx)?.name ?? null;
}

export function isOff(device: Device, state: DeviceState | undefined): boolean {
  if (!state) return false;
  if (state.brightness <= 0) return true;
  return modeName(device, state)?.toLowerCase() === 'off';
}

/**
 * Up to `max` LED colors for the dot strip, scaled by brightness. Long devices are
 * sampled evenly so the strip still reflects their whole length. Returns null when
 * there is no state yet.
 */
export function ledStrip(device: Device, state: DeviceState | undefined, max = 64): Color[] | null {
  const all = allLedColors(device, state);
  if (!all || !state) return null;
  const factor = isOff(device, state) ? 0 : state.brightness / MAX_BRIGHTNESS;
  const pick =
    all.length <= max ? all : Array.from({ length: max }, (_, i) => all[Math.floor((i * all.length) / max)]);
  return pick.map((c) => scaleColor(c, factor));
}

export function totalLeds(devices: Device[]): number {
  return devices.reduce((n, d) => n + d.led_count, 0);
}

const KIND_LABEL: Record<DeviceType, string> = {
  Motherboard: 'Motherboard',
  Dram: 'Memory',
  Gpu: 'Graphics',
  Cooler: 'Cooling',
  LedStrip: 'LED strip',
  Keyboard: 'Keyboard',
  Mouse: 'Mouse',
  Mousemat: 'Mousemat',
  Headset: 'Headset',
  HeadsetStand: 'Headset stand',
  Gamepad: 'Gamepad',
  Light: 'Light',
  Speaker: 'Speaker',
  Virtual: 'Virtual',
  Storage: 'Storage',
  Case: 'Case',
  Microphone: 'Microphone',
  Accessory: 'Accessory',
  Keypad: 'Keypad',
  Laptop: 'Laptop',
  Monitor: 'Monitor',
  Unknown: 'Device'
};

export const kindLabel = (k: DeviceType): string => KIND_LABEL[k] ?? 'Device';

const BACKEND_LABEL: Record<string, string> = { openrgb: 'OpenRGB', dynlight: 'Dynamic Lighting', nzxt: 'NZXT', mock: 'Demo' };
export const backendLabel = (id: string): string => BACKEND_LABEL[id] ?? id;

export function sceneLines(name: string): [string, string | null] {
  const t = sceneLabel(name).trim().toUpperCase();
  const i = t.indexOf(' ');
  if (i < 0) return [t, null];
  return [t.slice(0, i), t.slice(i + 1)];
}
