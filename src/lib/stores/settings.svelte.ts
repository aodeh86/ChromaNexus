// Persisted app settings. Author: Adel Odeh (AO).
import type { OpenRgbSettings, Settings } from '../types.gen';
import type { Deps, Unlisten } from './deps';

export class SettingsStore {
  value = $state<Settings | null>(null);
  #deps: Deps | null = null;

  async init(deps: Deps): Promise<Unlisten> {
    this.#deps = deps;
    try {
      this.value = await deps.api.getSettings();
    } catch (e) {
      deps.onError?.(e);
    }
    return () => {};
  }

  async update(patch: Partial<Settings>): Promise<void> {
    const deps = this.#deps;
    const prev = this.value;
    if (!deps || !prev) return;
    const next = { ...prev, ...patch };
    this.value = next;
    try {
      await deps.api.setSettings($state.snapshot(next) as Settings);
    } catch (e) {
      this.value = prev;
      deps.onError?.(e);
    }
  }

  /** Saves the audio source through its own command and mirrors it here. */
  async setAudioSource(value: string): Promise<void> {
    const deps = this.#deps;
    const prev = this.value;
    if (!deps || !prev) return;
    this.value = { ...prev, audio_source: value };
    try {
      await deps.api.setAudioSource(value);
    } catch (e) {
      this.value = prev;
      deps.onError?.(e);
    }
  }

  updateOpenRgb(patch: Partial<OpenRgbSettings>): Promise<void> {
    if (!this.value) return Promise.resolve();
    return this.update({ openrgb: { ...this.value.openrgb, ...patch } });
  }

  /** Moves a backend one slot up (-1) or down (+1) in the priority list. */
  movePriority(id: string, delta: -1 | 1): Promise<void> {
    if (!this.value) return Promise.resolve();
    const list = [...this.value.prefer_backend];
    const i = list.indexOf(id);
    const j = i + delta;
    if (i < 0 || j < 0 || j >= list.length) return Promise.resolve();
    [list[i], list[j]] = [list[j], list[i]];
    return this.update({ prefer_backend: list });
  }
}

export const settingsStore = new SettingsStore();
