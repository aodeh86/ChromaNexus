// Lighting page logic: scene categories, tabs, effect grouping. Author: Adel Odeh (AO).
import type { BuiltinScene, EffectInfo } from './effects.gen';
import type { LookType } from './effects';

export type SceneCategory = 'fps' | 'racing' | 'cyber' | 'ambient' | 'nature' | 'focus' | 'night' | 'party' | 'reactive';
export type TabKey = SceneCategory | 'mine' | 'favorites';

export const TABS: { key: TabKey; label: string }[] = [
  { key: 'favorites', label: 'Favourites' },
  { key: 'fps', label: 'FPS / Battle' },
  { key: 'racing', label: 'Racing' },
  { key: 'cyber', label: 'Cyber' },
  { key: 'ambient', label: 'Ambient' },
  { key: 'nature', label: 'Nature' },
  { key: 'focus', label: 'Focus' },
  { key: 'night', label: 'Night' },
  { key: 'party', label: 'Party' },
  { key: 'reactive', label: 'Reactive' },
  { key: 'mine', label: 'My Scenes' }
];

export const REACTIVE_NOTE = "Listens to your PC's sound output only while a Reactive scene is on. Nothing is recorded.";

/** Scene metadata as it may arrive from the backend (older builds have no category). */
export type SceneMeta = BuiltinScene;

const CATS = new Set<string>(TABS.map((t) => t.key).filter((k) => k !== 'mine' && k !== 'favorites'));

/** Category of a built-in scene; scenes without one fall under Ambient. */
export function sceneCategory(s: SceneMeta): SceneCategory {
  return s.category && CATS.has(s.category) ? (s.category as SceneCategory) : 'ambient';
}

export function builtinsIn(builtin: SceneMeta[], tab: TabKey): SceneMeta[] {
  return tab === 'mine' || tab === 'favorites' ? [] : builtin.filter((s) => sceneCategory(s) === tab);
}

export function tabCounts(builtin: SceneMeta[], userCount: number, favoriteCount = 0): Record<TabKey, number> {
  const out = Object.fromEntries(TABS.map((t) => [t.key, 0])) as Record<TabKey, number>;
  for (const s of builtin) out[sceneCategory(s)]++;
  out.mine = userCount;
  out.favorites = favoriteCount;
  return out;
}

/** Tab that holds the live scene: `builtin:Name` or a saved scene name. */
export function liveTab(active: string | null, builtin: SceneMeta[], userNames: string[]): TabKey | null {
  if (!active) return null;
  if (active.startsWith('builtin:')) {
    const s = builtin.find((b) => b.name === active.slice(8));
    return s ? sceneCategory(s) : null;
  }
  return userNames.includes(active) ? 'mine' : null;
}

const isTab = (v: unknown): v is TabKey => typeof v === 'string' && TABS.some((t) => t.key === v);

/** Remembered tab if valid, else the live scene's tab, else the first one. */
export function resolveTab(stored: string | null, live: TabKey | null): TabKey {
  if (isTab(stored)) return stored;
  return live ?? 'fps';
}

/** Stable favourite key of a built-in scene. */
export const builtinKey = (name: string): string => `builtin:${name}`;

/** Starred scenes that still exist: built-ins in catalog order, then saved scenes in list order. */
export function favoriteScenes(favorites: string[], builtin: SceneMeta[], userNames: string[]): { builtin: SceneMeta[]; user: string[] } {
  const set = new Set(favorites);
  return { builtin: builtin.filter((b) => set.has(builtinKey(b.name))), user: userNames.filter((n) => set.has(n)) };
}

const TAB_KEY = 'chroma.lighting.tab';

function safeStorage(): Storage | null {
  try {
    return typeof localStorage === 'undefined' ? null : localStorage;
  } catch {
    return null;
  }
}

export function loadTab(storage: Pick<Storage, 'getItem'> | null = safeStorage()): string | null {
  try {
    return storage?.getItem(TAB_KEY) ?? null;
  } catch {
    return null;
  }
}

export function saveTab(tab: TabKey, storage: Pick<Storage, 'setItem'> | null = safeStorage()): void {
  try {
    storage?.setItem(TAB_KEY, tab);
  } catch {
    /* storage unavailable: the tab is just not remembered */
  }
}

// ---- effect chips -------------------------------------------------------------------------------

/** Chips shown before "More...", most used first. */
export const FEATURED_LOOKS = ['breathing', 'neon_pulse', 'rainbow_wave', 'comet', 'fire', 'solid'];

/** Visible chips: the featured ones that exist, plus the live one so it is never hidden. */
export function visibleLooks(types: LookType[], currentKey: string | null, featured: string[] = FEATURED_LOOKS): LookType[] {
  const out = featured.map((k) => types.find((t) => t.key === k)).filter((t): t is LookType => !!t);
  const cur = types.find((t) => t.key === currentKey);
  if (cur && !out.includes(cur)) out.push(cur);
  return out;
}

const GROUP_LABEL: Record<string, string> = Object.fromEntries([...TABS.map((t) => [t.key, t.label]), ['other', 'Other']]);

/** Fallback groups for effects whose metadata carries no category yet. */
const FALLBACK: Record<string, string> = {
  neon: 'cyber',
  neon_pulse: 'cyber',
  breathing: 'ambient',
  color_cycle: 'party',
  rainbow_wave: 'party',
  comet: 'racing',
  fire: 'nature',
  aurora: 'nature',
  static_gradient: 'ambient'
};

export function lookCategory(t: LookType, catalog: EffectInfo[]): string {
  const info = catalog.find((e) => e.id === t.effect) as (EffectInfo & { category?: string }) | undefined;
  return info?.category ?? FALLBACK[t.effect] ?? 'other';
}

/** Every look grouped by category, in tab order; empty groups are dropped. */
export function groupLooks(types: LookType[], catalog: EffectInfo[]): { key: string; label: string; looks: LookType[] }[] {
  const order = [...TABS.map((t) => t.key as string).filter((k) => k !== 'mine' && k !== 'favorites'), 'other'];
  return order
    .map((key) => ({ key, label: GROUP_LABEL[key] ?? key, looks: types.filter((t) => lookCategory(t, catalog) === key) }))
    .filter((g) => g.looks.length > 0);
}

/** Display name of a scene key: `builtin:Name` becomes `Name`. */
export const sceneLabel = (key: string): string => key.replace(/^builtin:/, '');
