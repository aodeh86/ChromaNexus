// Conflict list, exclusion settings and paused devices. Author: Adel Odeh (AO).
import type { CloseReport, ClosePreview, Conflict, ConflictSettings } from '../conflicts.gen';
import { pausedBy, ruleModeFor, visibleConflicts } from '../conflicts';
import type { DeviceId } from '../types.gen';
import type { Deps, Unlisten } from './deps';

const EMPTY: ConflictSettings = { rules: [], auto_yield: true, dismissed: [] };

export class ConflictsStore {
  /** Unfiltered list as sent by the backend. */
  all = $state<Conflict[]>([]);
  settings = $state<ConflictSettings>({ ...EMPTY });
  excluded = $state<DeviceId[]>([]);
  loaded = $state(false);
  #deps: Deps | null = null;

  get visible(): Conflict[] {
    return visibleConflicts(this.all, this.settings);
  }

  /** Name of the app (or "Rule") pausing a device, or null when it is active. */
  pausedLabel(id: DeviceId): string | null {
    if (!this.excluded.includes(id)) return null;
    return pausedBy(id, this.all, this.settings) ?? 'Rule';
  }

  async init(deps: Deps): Promise<Unlisten> {
    this.#deps = deps;
    const off = await deps.events.onConflictsChanged((list) => {
      this.all = list;
      void this.#refresh();
    });
    try {
      const [all, settings, excluded] = await Promise.all([
        deps.api.listConflicts(),
        deps.api.getConflictSettings(),
        deps.api.listExcluded()
      ]);
      this.all = all;
      this.settings = settings;
      this.excluded = excluded;
    } catch (e) {
      deps.onError?.(e);
    }
    this.loaded = true;
    return off;
  }

  async #refresh(): Promise<void> {
    const deps = this.#deps;
    if (!deps) return;
    try {
      const [settings, excluded] = await Promise.all([deps.api.getConflictSettings(), deps.api.listExcluded()]);
      this.settings = settings;
      this.excluded = excluded;
    } catch (e) {
      deps.onError?.(e);
    }
  }

  async rescan(): Promise<void> {
    try {
      this.all = await this.#deps!.api.rescanConflicts();
      await this.#refresh();
    } catch (e) {
      this.#deps?.onError?.(e);
    }
  }

  async save(next: ConflictSettings): Promise<void> {
    const deps = this.#deps;
    if (!deps) return;
    const prev = this.settings;
    this.settings = next;
    try {
      await deps.api.setConflictSettings($state.snapshot(next) as ConflictSettings);
      await this.#refresh();
    } catch (e) {
      this.settings = prev;
      deps.onError?.(e);
    }
  }

  #withoutApp(appId: string): ConflictSettings['rules'] {
    return this.settings.rules.filter((r) => !(typeof r === 'object' && 'App' in r && r.App.app_id === appId));
  }

  setAppMode(appId: string, mode: 'YieldDevices' | 'Ignore'): Promise<void> {
    return this.save({ ...this.settings, rules: [...this.#withoutApp(appId), { App: { app_id: appId, mode } }] });
  }

  modeOf(appId: string): 'YieldDevices' | 'Ignore' | null {
    return ruleModeFor(this.settings, appId);
  }

  async dismiss(appId: string): Promise<void> {
    try {
      await this.#deps!.api.dismissConflict(appId);
      await this.#refresh();
    } catch (e) {
      this.#deps?.onError?.(e);
    }
  }

  restore(appId: string): Promise<void> {
    return this.save({ ...this.settings, dismissed: this.settings.dismissed.filter((x) => x !== appId) });
  }

  removeRule(index: number): Promise<void> {
    return this.save({ ...this.settings, rules: this.settings.rules.filter((_, i) => i !== index) });
  }

  /** What closing the app would end. Throws the API error. */
  preview(appId: string): Promise<ClosePreview> {
    return this.#deps!.api.previewCloseConflictingApp(appId);
  }

  /** Close the app, then pick up the new conflict list. Throws the API error. */
  async closeApp(appId: string, includeServices: boolean): Promise<CloseReport> {
    const r = await this.#deps!.api.closeConflictingApp(appId, includeServices);
    await this.#afterClose();
    return r;
  }

  /** Stop the app's services with administrator rights (UAC). Throws the API error. */
  async closeAppElevated(appId: string): Promise<CloseReport> {
    const r = await this.#deps!.api.closeConflictingAppElevated(appId);
    await this.#afterClose();
    return r;
  }

  async #afterClose(): Promise<void> {
    try {
      this.all = await this.#deps!.api.rescanConflicts();
      await this.#refresh();
    } catch (e) {
      this.#deps?.onError?.(e);
    }
  }

  setAutoYield(v: boolean): Promise<void> {
    return this.save({ ...this.settings, auto_yield: v });
  }
}

export const conflictsStore = new ConflictsStore();
