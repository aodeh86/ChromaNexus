import { describe, expect, it } from 'vitest';
import { EFFECT_CATALOG, LOOK_TYPES } from './effects';
import { builtinKey, builtinsIn, favoriteScenes, groupLooks, liveTab, loadTab, resolveTab, saveTab, sceneCategory, tabCounts, TABS, visibleLooks, type SceneMeta } from './scenes';

const eff = { id: 'fire', params: {} } as unknown as SceneMeta['effect'];
const s = (name: string, category?: string): SceneMeta => ({ name, description: '', effect: eff, category: category as SceneMeta['category'] });
const scenes = [s('A', 'fps'), s('B', 'fps'), s('C', 'racing'), s('D', 'reactive'), s('E'), s('F', 'bogus')];

describe('scene tabs', () => {
  it('has the eleven tabs in order', () => {
    expect(TABS.map((t) => t.key)).toEqual(['favorites', 'fps', 'racing', 'cyber', 'ambient', 'nature', 'focus', 'night', 'party', 'reactive', 'mine']);
  });
  it('counts per tab; unknown or missing categories land in ambient', () => {
    const c = tabCounts(scenes, 3);
    expect(c).toMatchObject({ fps: 2, racing: 1, cyber: 0, ambient: 2, reactive: 1, mine: 3 });
    expect(sceneCategory(s('X', 'bogus'))).toBe('ambient');
  });
  it('counts favourites and lists only starred scenes that still exist', () => {
    expect(tabCounts(scenes, 0, 2).favorites).toBe(2);
    const f = favoriteScenes([builtinKey('B'), builtinKey('A'), 'Mine', 'Gone'], scenes, ['Mine', 'Other']);
    expect(f.builtin.map((x) => x.name)).toEqual(['A', 'B']);
    expect(f.user).toEqual(['Mine']);
  });
  it('filters builtins by tab; My Scenes has none', () => {
    expect(builtinsIn(scenes, 'fps').map((x) => x.name)).toEqual(['A', 'B']);
    expect(builtinsIn(scenes, 'mine')).toEqual([]);
  });
  it('finds the tab of the live scene', () => {
    expect(liveTab('builtin:C', scenes, [])).toBe('racing');
    expect(liveTab('Mine', scenes, ['Mine'])).toBe('mine');
    expect(liveTab('Gone', scenes, ['Mine'])).toBeNull();
    expect(liveTab(null, scenes, [])).toBeNull();
    expect(liveTab('builtin:nope', scenes, [])).toBeNull();
  });
  it('default tab: remembered, else live scene, else first', () => {
    expect(resolveTab('party', 'racing')).toBe('party');
    expect(resolveTab(null, 'racing')).toBe('racing');
    expect(resolveTab('junk', null)).toBe('fps');
  });
  it('remembers the tab and survives broken storage', () => {
    const mem = new Map<string, string>();
    const st = { getItem: (k: string) => mem.get(k) ?? null, setItem: (k: string, v: string) => void mem.set(k, v) };
    saveTab('nature', st);
    expect(loadTab(st)).toBe('nature');
    const bad = {
      getItem: () => {
        throw new Error('x');
      },
      setItem: () => {
        throw new Error('x');
      }
    };
    expect(loadTab(bad)).toBeNull();
    expect(() => saveTab('fps', bad)).not.toThrow();
  });
});

describe('effect chips', () => {
  it('shows featured looks plus the live one', () => {
    expect(visibleLooks(LOOK_TYPES, 'solid').map((t) => t.key)).toContain('breathing');
    const v = visibleLooks(LOOK_TYPES, 'aurora').map((t) => t.key);
    expect(v[v.length - 1]).toBe('aurora');
  });
  it('groups every look once, no empty groups', () => {
    const g = groupLooks(LOOK_TYPES, EFFECT_CATALOG);
    expect(g.flatMap((x) => x.looks).length).toBe(LOOK_TYPES.length);
    expect(g.every((x) => x.looks.length > 0)).toBe(true);
  });
});
