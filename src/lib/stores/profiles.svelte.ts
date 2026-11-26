// Scenes (profiles). Author: Adel Odeh (AO).
import type { ApplyReport, ProfileMeta } from '../types.gen';
import type { Deps, Unlisten } from './deps';

export class ProfilesStore {
  list = $state<ProfileMeta[]>([]);
  /** Name of the scene that is currently live (last applied). */
  active = $state<string | null>(null);
  lastReport = $state<{ name: string; report: ApplyReport } | null>(null);
  #deps: Deps | null = null;

  async init(deps: Deps, initialActive: string | null = null): Promise<Unlisten> {
    this.#deps = deps;
    this.active = initialActive;
    const un = await deps.events.onProfileApplied((e) => {
      this.active = e.name;
      this.lastReport = e;
    });
    await this.refresh();
    return un;
  }

  async refresh(): Promise<void> {
    const d = this.#deps;
    if (!d) return;
    try {
      this.list = [...(await d.api.listProfiles())].sort((a, b) => a.name.localeCompare(b.name));
    } catch (e) {
      d.onError?.(e);
    }
  }

  exists(name: string): boolean {
    const n = name.trim().toLowerCase();
    return this.list.some((p) => p.name.toLowerCase() === n);
  }

  /** Runs `fn`, refreshes the list, reports failures. Returns true on success. */
  async #mutate(fn: (d: Deps) => Promise<unknown>): Promise<boolean> {
    const d = this.#deps;
    if (!d) return false;
    try {
      await fn(d);
      await this.refresh();
      return true;
    } catch (e) {
      d.onError?.(e);
      return false;
    }
  }

  saveCurrent(name: string): Promise<boolean> {
    const n = name.trim();
    if (!n) return Promise.resolve(false);
    return this.#mutate(async (d) => {
      await d.api.saveProfile(n);
      this.active = n;
    });
  }

  apply(name: string): Promise<boolean> {
    return this.#mutate(async (d) => {
      const report = await d.api.applyProfile(name);
      this.active = name;
      this.lastReport = { name, report };
    });
  }

  rename(from: string, to: string): Promise<boolean> {
    const n = to.trim();
    if (!n || n === from) return Promise.resolve(false);
    return this.#mutate(async (d) => {
      await d.api.renameProfile(from, n);
      if (this.active === from) this.active = n;
    });
  }

  remove(name: string): Promise<boolean> {
    return this.#mutate(async (d) => {
      await d.api.deleteProfile(name);
      if (this.active === name) this.active = null;
    });
  }

  import(path: string): Promise<boolean> {
    return this.#mutate((d) => d.api.importProfile(path));
  }

  async export(name: string, path: string): Promise<boolean> {
    const d = this.#deps;
    if (!d) return false;
    try {
      await d.api.exportProfile(name, path);
      return true;
    } catch (e) {
      d.onError?.(e);
      return false;
    }
  }
}

export const profilesStore = new ProfilesStore();
