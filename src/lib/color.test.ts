import { describe, expect, it } from 'vitest';
import { averageColor, colorsEqual, hsvToRgb, luma, parseHex, rgbToHsv, scaleColor, toHex } from './color';

describe('hex', () => {
  it('parses 6 and 3 digit forms, with or without #', () => {
    expect(parseHex('#7b5cff')).toEqual({ r: 123, g: 92, b: 255 });
    expect(parseHex('7B5CFF')).toEqual({ r: 123, g: 92, b: 255 });
    expect(parseHex('#fa0')).toEqual({ r: 255, g: 170, b: 0 });
    expect(parseHex('  #000 ')).toEqual({ r: 0, g: 0, b: 0 });
  });
  it('rejects invalid input', () => {
    for (const bad of ['', '#12', '#12345', 'zzzzzz', '#1234567', '12 34 56']) {
      expect(parseHex(bad)).toBeNull();
    }
  });
  it('formats upper-case and pads', () => {
    expect(toHex({ r: 0, g: 5, b: 255 })).toBe('#0005FF');
    expect(toHex({ r: 300, g: -4, b: 12.6 })).toBe('#FF000D');
  });
  it('round-trips', () => {
    for (const h of ['#000000', '#FFFFFF', '#7B5CFF', '#FF3B30', '#00C7FF']) {
      expect(toHex(parseHex(h)!)).toBe(h);
    }
  });
});

describe('hsv', () => {
  it('converts primaries', () => {
    expect(rgbToHsv({ r: 255, g: 0, b: 0 })).toEqual({ h: 0, s: 1, v: 1 });
    expect(rgbToHsv({ r: 0, g: 255, b: 0 }).h).toBe(120);
    expect(rgbToHsv({ r: 0, g: 0, b: 255 }).h).toBe(240);
    expect(rgbToHsv({ r: 0, g: 0, b: 0 })).toEqual({ h: 0, s: 0, v: 0 });
    expect(rgbToHsv({ r: 255, g: 255, b: 255 })).toEqual({ h: 0, s: 0, v: 1 });
  });
  it('wraps negative hue and handles 360', () => {
    expect(hsvToRgb(360, 1, 1)).toEqual({ r: 255, g: 0, b: 0 });
    expect(hsvToRgb(-120, 1, 1)).toEqual({ r: 0, g: 0, b: 255 });
  });
  it('round-trips rgb -> hsv -> rgb', () => {
    for (const c of [
      { r: 123, g: 92, b: 255 },
      { r: 10, g: 200, b: 30 },
      { r: 255, g: 204, b: 0 },
      { r: 1, g: 2, b: 3 },
      { r: 128, g: 128, b: 128 }
    ]) {
      const { h, s, v } = rgbToHsv(c);
      expect(hsvToRgb(h, s, v)).toEqual(c);
    }
  });
  it('clamps s and v', () => {
    expect(hsvToRgb(0, 5, 5)).toEqual({ r: 255, g: 0, b: 0 });
    expect(hsvToRgb(0, -1, 0.5)).toEqual({ r: 128, g: 128, b: 128 });
  });
});

describe('misc', () => {
  it('scales and compares', () => {
    expect(scaleColor({ r: 200, g: 100, b: 50 }, 0.5)).toEqual({ r: 100, g: 50, b: 25 });
    expect(scaleColor({ r: 200, g: 100, b: 50 }, 2)).toEqual({ r: 200, g: 100, b: 50 });
    expect(colorsEqual({ r: 1, g: 2, b: 3 }, { r: 1, g: 2, b: 3 })).toBe(true);
    expect(colorsEqual({ r: 1, g: 2, b: 3 }, { r: 1, g: 2, b: 4 })).toBe(false);
  });
  it('averages and measures luma', () => {
    expect(averageColor([])).toEqual({ r: 0, g: 0, b: 0 });
    expect(averageColor([{ r: 0, g: 0, b: 0 }, { r: 255, g: 255, b: 255 }])).toEqual({ r: 128, g: 128, b: 128 });
    expect(luma({ r: 255, g: 255, b: 255 })).toBeCloseTo(1);
    expect(luma({ r: 0, g: 0, b: 0 })).toBe(0);
  });
});
