// Pure helpers for the zone setup wizard. Author: Adel Odeh (AO).
import type { Color } from './types.gen';

export const WIZARD_PRESETS = [8, 12, 16, 20, 24, 40] as const;
export const MAX_FANS = 6;

export const WHITE: Color = { r: 255, g: 255, b: 255 };
export const END_RED: Color = { r: 255, g: 0, b: 0 };

export const clamp = (n: number, min: number, max: number): number => Math.max(min, Math.min(max, Math.round(n)));

/** Total LED count for `fans` fans with `perFan` LEDs each, clamped to the zone range. */
export function presetTotal(perFan: number, fans: number, range: [number, number]): number {
  return clamp(perFan * fans, range[0], range[1]);
}

/**
 * Colors that make each fan show as one block: LEDs are lit in alternating
 * blocks of `block` (white, accent, white, ...) and the last LED is red to
 * mark where the strip ends.
 */
export function blockPattern(count: number, block: number, accent: Color, alt: Color = WHITE, end: Color = END_RED): Color[] {
  const n = Math.max(0, Math.floor(count));
  const b = Math.max(1, Math.floor(block));
  const out: Color[] = [];
  for (let i = 0; i < n; i++) out.push(Math.floor(i / b) % 2 === 0 ? { ...alt } : { ...accent });
  if (n > 0) out[n - 1] = { ...end };
  return out;
}

/** Number of whole blocks a count splits into (a trailing partial block counts). */
export const blockCount = (count: number, block: number): number => Math.ceil(count / Math.max(1, block));

/** Hint for a hub zone resized below its maximum, or null when none applies. */
export function partialHint(count: number, range: [number, number], hub: boolean): string | null {
  if (!hub || count >= range[1]) return null;
  return `LEDs beyond ${count} keep their last color. Use the highest count that lights every fan fully.`;
}

/** Hub-type zone: a resizable channel whose maximum holds several fans (a fan hub, not a strip header). */
export const isHubZone = (zone: { resizable: [number, number] | null }): boolean => !!zone.resizable && zone.resizable[1] >= 48;

interface ResizeApi {
  resizeZone(device: string, zone: number, size: number): Promise<import('./types.gen').Device>;
  setLedColors(device: string, zone: number | null, colors: Color[]): Promise<void>;
}

/**
 * Resize a zone. When it shrinks, the whole zone is first set to black at its previous
 * length, so LEDs that fall outside the new size are off instead of stuck on an old color.
 */
export async function resizeBlanking(api: ResizeApi, device: string, zone: number, previous: number, size: number) {
  if (size < previous) await api.setLedColors(device, zone, Array.from({ length: previous }, () => ({ r: 0, g: 0, b: 0 })));
  return api.resizeZone(device, zone, size);
}
