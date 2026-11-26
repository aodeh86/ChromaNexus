// App update state: check, announce, install. Author: Adel Odeh (AO).
import type { UpdateInfo, UpdateProgress } from '../api';
import { AUTO_CHECK_DELAY_MS, shouldAutoCheck } from '../updates';
import type { Deps, Unlisten } from './deps';

export type UpdatePhase = 'idle' | 'checking' | 'available' | 'downloading' | 'error';

export class UpdatesStore {
  phase = $state<UpdatePhase>('idle');
  version = $state('');
  info = $state<UpdateInfo | null>(null);
  progress = $state<UpdateProgress | null>(null);
  /** Last manual check found nothing newer. */
  upToDate = $state(false);
  /** The banner was dismissed for this session. */
  hidden = $state(false);
  #deps: Deps | null = null;
  #timer: ReturnType<typeof setTimeout> | null = null;
  #remember: (nowS: number) => void = () => {};

  async init(deps: Deps): Promise<Unlisten> {
    this.#deps = deps;
    try {
      this.version = await deps.api.appVersion();
    } catch {
      this.version = '';
    }
    return () => this.stopAuto();
  }

  /**
   * Schedules the silent startup check. `read` supplies the current setting and last check time;
   * `remember` stores the time of a finished check.
   */
  startAuto(
    read: () => { enabled: boolean; last: number },
    remember: (nowS: number) => void,
    delayMs = AUTO_CHECK_DELAY_MS,
    now: () => number = () => Math.floor(Date.now() / 1000)
  ): void {
    this.#remember = remember;
    this.stopAuto();
    this.#timer = setTimeout(() => {
      this.#timer = null;
      const { enabled, last } = read();
      if (shouldAutoCheck(enabled, last, now())) void this.check(false, now);
    }, delayMs);
  }

  stopAuto(): void {
    if (this.#timer) clearTimeout(this.#timer);
    this.#timer = null;
  }

  /** `manual` shows failures and "up to date"; the silent check never bothers the user. */
  async check(manual: boolean, now: () => number = () => Math.floor(Date.now() / 1000)): Promise<void> {
    const deps = this.#deps;
    if (!deps || this.phase === 'checking' || this.phase === 'downloading') return;
    const before = this.phase;
    this.phase = 'checking';
    this.upToDate = false;
    try {
      const u = await deps.api.checkUpdate();
      this.#remember(now());
      if (u) {
        this.info = u;
        this.phase = 'available';
        this.hidden = false;
      } else {
        this.info = null;
        this.phase = 'idle';
        this.upToDate = manual;
      }
    } catch (e) {
      this.phase = before === 'available' ? 'available' : 'idle';
      if (manual) deps.onError?.(e);
    }
  }

  async install(): Promise<void> {
    const deps = this.#deps;
    if (!deps || this.phase !== 'available') return;
    this.phase = 'downloading';
    this.progress = { done: 0, total: null };
    try {
      await deps.api.installUpdate((p) => (this.progress = p));
    } catch (e) {
      this.phase = 'available';
      this.progress = null;
      deps.onError?.(e);
    }
  }

  dismiss(): void {
    this.hidden = true;
  }

  get showBanner(): boolean {
    return this.phase === 'downloading' || (this.phase === 'available' && !this.hidden);
  }
}

export const updatesStore = new UpdatesStore();
