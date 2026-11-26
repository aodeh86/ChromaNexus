import { describe, expect, it } from 'vitest';
import { blockCount, blockPattern, END_RED, presetTotal, WHITE } from './wizard';

const A = { r: 10, g: 20, b: 30 };

describe('blockPattern', () => {
  it('alternates blocks and marks the last LED red', () => {
    const p = blockPattern(24, 8, A);
    expect(p).toHaveLength(24);
    expect(p.slice(0, 8).every((c) => c.r === WHITE.r)).toBe(true);
    expect(p.slice(8, 16).every((c) => c.r === A.r && c.g === A.g)).toBe(true);
    expect(p.slice(16, 23).every((c) => c.r === WHITE.r)).toBe(true);
    expect(p[23]).toEqual(END_RED);
  });
  it('handles partial blocks, tiny and empty counts', () => {
    expect(blockPattern(0, 8, A)).toEqual([]);
    expect(blockPattern(1, 8, A)).toEqual([END_RED]);
    expect(blockPattern(10, 0, A)).toHaveLength(10);
    expect(blockCount(10, 8)).toBe(2);
    expect(blockCount(24, 8)).toBe(3);
  });
  it('clamps presets to the zone range', () => {
    expect(presetTotal(40, 6, [1, 200])).toBe(200);
    expect(presetTotal(8, 1, [16, 200])).toBe(16);
    expect(presetTotal(12, 3, [1, 200])).toBe(36);
  });
});

describe('partial zone guard', () => {
  it('hints only below the max on hub zones', async () => {
    const { partialHint, isHubZone } = await import('./wizard');
    expect(partialHint(40, [1, 96], true)).toContain('beyond 40');
    expect(partialHint(96, [1, 96], true)).toBeNull();
    expect(partialHint(40, [1, 96], false)).toBeNull();
    expect(isHubZone({ resizable: [1, 96] })).toBe(true);
    expect(isHubZone({ resizable: [1, 30] })).toBe(false);
    expect(isHubZone({ resizable: null })).toBe(false);
  });

  it('blanks the old length before shrinking, in order', async () => {
    const { resizeBlanking } = await import('./wizard');
    const calls: string[] = [];
    const api = {
      setLedColors: async (_d: string, _z: number | null, c: unknown[]) => void calls.push(`black:${c.length}`),
      resizeZone: async (_d: string, _z: number, n: number) => {
        calls.push(`resize:${n}`);
        return {} as never;
      }
    };
    await resizeBlanking(api, 'd', 1, 40, 16);
    await resizeBlanking(api, 'd', 1, 16, 30);
    await resizeBlanking(api, 'd', 1, 30, 30);
    expect(calls).toEqual(['black:40', 'resize:16', 'resize:30', 'resize:30']);
  });
});
