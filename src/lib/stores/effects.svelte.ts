// Software effects: catalog, the running effect, built-in scenes. Author: Adel Odeh (AO).
import { EFFECT_CATALOG, defaultParams, paramsFromRef, sameEffect, sanitizeParams, switchLook, type LookType } from '../effects';
import { createCoalescer, type Coalescer, type CoalescerOptions } from '../coalesce';
import type { BuiltinScene, EffectInfo, EffectParams } from '../effects.gen';
import type { EffectRef } from '../types.gen';
import { loadTab, resolveTab, saveTab, type TabKey } from '../scenes';
import type { Deps, Unlisten } from './deps';

export class EffectsStore {
  catalog = $state<EffectInfo[]>(EFFECT_CATALOG);
  builtin = $state<BuiltinScene[]>([]);
  /** The effect running right now (software ticker or hardware modes). */
  active = $state<EffectRef | null>(null);
  /** Effect of every saved scene that has one, by scene name. */
  sceneEffects = $state<Record<string, EffectRef>>({});
  busy = $state(false);
  /** Starred scene keys (`builtin:<name>` or a saved scene name). */
  favorites = $state<string[]>([]);
  /** Lighting page category tab; null until first resolved. */
  tab = $state<TabKey | null>(null);
  /** The last look that ran, so the On switch can bring it back. */
  lastLook = $state<EffectRef | null>(null);
  #deps: Deps | null = null;
  /** Live tuning is sent at most 10 times a second (tests may replace the timing). */
  tuneOptions: CoalescerOptions = { intervalMs: 100 };
  #co: Coalescer | null = null;
  #inflight = 0;

  info(id: string): EffectInfo | undefined {
    return this.catalog.find((e) => e.id === id);
  }

  name(id: string): string {
    return this.info(id)?.name ?? id;
  }

  isLive(ref: EffectRef | null): boolean {
    return sameEffect(this.active, ref);
  }

  async init(deps: Deps): Promise<Unlisten> {
    this.#deps = deps;
    const un = await deps.events.onEffectChanged((e) => {
      // While a drag is being sent, echoes of older values must not move the sliders back.
      if (e && this.active?.id === e.id && this.#tuning()) return;
      this.active = e;
      if (e) this.lastLook = e;
    });
    try {
      const [catalog, builtin, active, favorites] = await Promise.all([deps.api.effectCatalog(), deps.api.listBuiltinScenes(), deps.api.getEffect(), deps.api.getFavorites()]);
      this.favorites = favorites;
      if (catalog.length > 0) this.catalog = catalog;
      this.builtin = builtin;
      this.active = active;
      if (active) this.lastLook = active;
    } catch (e) {
      deps.onError?.(e);
    }
    await this.refreshSceneEffects();
    return un;
  }

  /** Pick the first tab once: the remembered one, else the live scene's. */
  initTab(live: TabKey | null): TabKey {
    this.tab ??= resolveTab(loadTab(), live);
    return this.tab;
  }

  setTab(t: TabKey): void {
    this.tab = t;
    saveTab(t);
  }

  isFavorite(key: string): boolean {
    return this.favorites.includes(key);
  }

  /** Star or unstar a scene. The star flips at once and is put back if saving fails. */
  async toggleFavorite(key: string): Promise<void> {
    const d = this.#deps;
    if (!d) return;
    const on = !this.isFavorite(key);
    const before = this.favorites;
    this.favorites = on ? [...before, key] : before.filter((k) => k !== key);
    try {
      this.favorites = await d.api.setFavorite(key, on);
    } catch (e) {
      this.favorites = before;
      d.onError?.(e);
    }
  }

  async refreshSceneEffects(): Promise<void> {
    const d = this.#deps;
    if (!d) return;
    try {
      this.sceneEffects = Object.fromEntries(await d.api.listSceneEffects());
    } catch (e) {
      d.onError?.(e);
    }
  }

  #tuning(): boolean {
    return this.#inflight > 0 || (this.#co?.pending() ?? 0) > 0;
  }

  /**
   * Change the running effect's settings (speed, brightness) live. The screen updates at
   * once; the backend retunes the running effect without a restart. Calls are coalesced.
   */
  tune(params: EffectParams): void {
    const d = this.#deps;
    const a = this.active;
    if (!d || !a) return;
    const clean = sanitizeParams($state.snapshot(params) as EffectParams);
    this.active = { id: a.id, params: clean as unknown as EffectRef['params'] };
    this.lastLook = this.active;
    this.#co ??= createCoalescer({ ...this.tuneOptions, onError: (e) => d.onError?.(e) });
    this.#co.submit('tune', async () => {
      this.#inflight++;
      try {
        await d.api.updateEffectParams(clean);
      } finally {
        this.#inflight--;
      }
    });
  }

  /** Switch the live look to another type at once, keeping colors and speed where they fit. */
  async switchType(type: LookType): Promise<boolean> {
    const d = this.#deps;
    if (!d) return false;
    const info = this.info(type.effect);
    if (!info) return false;
    const from = this.active ? paramsFromRef(info, this.active.params) : defaultParams(info);
    // Colors of the running effect (any type) are the source, not the new type's defaults.
    const running = this.active?.params as Partial<EffectParams> | undefined;
    const next = switchLook(this.catalog, type, { ...from, colors: running?.colors?.length ? running.colors : from.colors });
    if (!next) return false;
    this.#co?.flush();
    return (await this.start(type.effect, next)) !== null;
  }

  /** The header switch: off stops the effect, on brings the last look back. */
  async setOn(on: boolean): Promise<boolean> {
    const d = this.#deps;
    if (!on) {
      // Off means dark everywhere: stop the effect, then brightness 0 on every device
      // (hardware brightness where supported, e.g. keyboards that hold their own color).
      const ok = await this.stop();
      try {
        await d?.api.setBrightness('All', 0);
      } catch (e) {
        d?.onError?.(e);
        return false;
      }
      return ok;
    }
    try {
      await d?.api.setBrightness('All', 100);
    } catch (e) {
      d?.onError?.(e);
    }
    const look = this.lastLook ?? (this.builtin[0]?.effect ?? null);
    if (!look) return false;
    const i = this.info(look.id);
    if (!i) return false;
    return (await this.start(look.id, paramsFromRef(i, look.params))) !== null;
  }

  /** Send the pending tuning now (slider released). */
  flushTune(): void {
    this.#co?.flush();
  }

  /** Start or replace the effect. Resolves with the number of devices, or null on failure. */
  async start(id: string, params: EffectParams): Promise<number | null> {
    const d = this.#deps;
    if (!d) return null;
    this.busy = true;
    try {
      const clean = sanitizeParams($state.snapshot(params) as EffectParams);
      const n = await d.api.startEffect(id, clean);
      this.active = { id, params: clean as unknown as EffectRef['params'] };
      this.lastLook = this.active;
      return n;
    } catch (e) {
      d.onError?.(e);
      return null;
    } finally {
      this.busy = false;
    }
  }

  async stop(): Promise<boolean> {
    const d = this.#deps;
    if (!d) return false;
    try {
      await d.api.stopEffect();
      this.active = null;
      return true;
    } catch (e) {
      d.onError?.(e);
      return false;
    }
  }

  /** Apply a built-in scene (an effect on every device). */
  async applyBuiltin(name: string): Promise<boolean> {
    const d = this.#deps;
    if (!d) return false;
    this.busy = true;
    try {
      await d.api.applyBuiltinScene(name);
      return true;
    } catch (e) {
      d.onError?.(e);
      return false;
    } finally {
      this.busy = false;
    }
  }

  async duplicate(name: string, params: EffectParams | null = null): Promise<string | null> {
    const d = this.#deps;
    if (!d) return null;
    try {
      const meta = await d.api.duplicateBuiltinScene(name, null, params ? sanitizeParams($state.snapshot(params) as EffectParams) : null);
      await this.refreshSceneEffects();
      return meta.name;
    } catch (e) {
      d.onError?.(e);
      return null;
    }
  }

  defaults(id: string): EffectParams | null {
    const i = this.info(id);
    return i ? defaultParams(i) : null;
  }
}

export const effectsStore = new EffectsStore();
