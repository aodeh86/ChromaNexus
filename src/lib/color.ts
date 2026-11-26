// Color helpers (hex / rgb / hsv). Author: Adel Odeh (AO).
import type { Color } from './types.gen';

export interface Hsv {
  /** Hue in degrees, 0..360 (exclusive). */
  h: number;
  /** Saturation 0..1. */
  s: number;
  /** Value 0..1. */
  v: number;
}

export const rgb = (r: number, g: number, b: number): Color => ({ r, g, b });

const clamp = (n: number, lo: number, hi: number): number => Math.min(hi, Math.max(lo, n));
export const clamp8 = (n: number): number => clamp(Math.round(Number.isFinite(n) ? n : 0), 0, 255);

/** Parses "#rgb", "rgb", "#rrggbb" or "rrggbb". Returns null when invalid. */
export function parseHex(input: string): Color | null {
  const m = /^#?([0-9a-f]{3}|[0-9a-f]{6})$/i.exec(input.trim());
  if (!m) return null;
  let h = m[1];
  if (h.length === 3) h = h[0] + h[0] + h[1] + h[1] + h[2] + h[2];
  const n = parseInt(h, 16);
  return { r: (n >> 16) & 255, g: (n >> 8) & 255, b: n & 255 };
}

/** Formats as upper-case "#RRGGBB". */
export function toHex(c: Color): string {
  const p = (n: number) => clamp8(n).toString(16).padStart(2, '0');
  return `#${p(c.r)}${p(c.g)}${p(c.b)}`.toUpperCase();
}

export function rgbToHsv(c: Color): Hsv {
  const r = c.r / 255;
  const g = c.g / 255;
  const b = c.b / 255;
  const max = Math.max(r, g, b);
  const min = Math.min(r, g, b);
  const d = max - min;
  let h = 0;
  if (d !== 0) {
    if (max === r) h = ((g - b) / d) % 6;
    else if (max === g) h = (b - r) / d + 2;
    else h = (r - g) / d + 4;
    h *= 60;
    if (h < 0) h += 360;
  }
  return { h, s: max === 0 ? 0 : d / max, v: max };
}

export function hsvToRgb(h: number, s: number, v: number): Color {
  const hh = ((h % 360) + 360) % 360;
  const ss = clamp(s, 0, 1);
  const vv = clamp(v, 0, 1);
  const c = vv * ss;
  const x = c * (1 - Math.abs(((hh / 60) % 2) - 1));
  const m = vv - c;
  let r = 0;
  let g = 0;
  let b = 0;
  if (hh < 60) [r, g, b] = [c, x, 0];
  else if (hh < 120) [r, g, b] = [x, c, 0];
  else if (hh < 180) [r, g, b] = [0, c, x];
  else if (hh < 240) [r, g, b] = [0, x, c];
  else if (hh < 300) [r, g, b] = [x, 0, c];
  else [r, g, b] = [c, 0, x];
  return { r: clamp8((r + m) * 255), g: clamp8((g + m) * 255), b: clamp8((b + m) * 255) };
}

export const colorsEqual = (a: Color, b: Color): boolean => a.r === b.r && a.g === b.g && a.b === b.b;

/** Multiplies channels by `factor` (0..1). */
export function scaleColor(c: Color, factor: number): Color {
  const f = clamp(factor, 0, 1);
  return { r: clamp8(c.r * f), g: clamp8(c.g * f), b: clamp8(c.b * f) };
}

/** Luma 0..1 (Rec. 709 weights on encoded values; good enough for contrast picks). */
export const luma = (c: Color): number => (0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b) / 255;

export function averageColor(list: Color[]): Color {
  if (list.length === 0) return { r: 0, g: 0, b: 0 };
  let r = 0;
  let g = 0;
  let b = 0;
  for (const c of list) {
    r += c.r;
    g += c.g;
    b += c.b;
  }
  const n = list.length;
  return { r: clamp8(r / n), g: clamp8(g / n), b: clamp8(b / n) };
}

export const PRESETS: Color[] = ['#7B5CFF', '#FF3B30', '#00C7FF', '#34C759', '#FFCC00', '#FF2D55', '#FFFFFF'].map(
  (h) => parseHex(h)!
);
