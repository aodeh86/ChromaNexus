// First-run wizard state. Author: Adel Odeh (AO).
import type { Conflict } from '../conflicts.gen';
import {
  back as flowBack,
  canGoto,
  channelCount,
  closeSelection,
  complete,
  defaultKeep,
  fixNext,
  goto as flowGoto,
  initialFlow,
  SETUP_COLOR,
  STEPS,
  testable,
  withAlwaysClose,
  type FixAnswer,
  type Flow,
  type TestPhase
} from '../setup';
import type { AutoSizeReport, EngineProbe, SetupState } from '../setup.gen';
import type { Color, Device, DeviceId } from '../types.gen';
import type { Deps, Unlisten } from './deps';
import { ui } from './ui.svelte';

export type TestStatus = 'wait' | 'testing' | 'lit' | 'skipped';

const BLACK: Color = { r: 0, g: 0, b: 0 };
const EMPTY: SetupState = { completed: true, smbus_elevated: false, always_close: [], allow_warned: [] };
const pause = (ms: number) => new Promise<void>((r) => setTimeout(r, ms));

export class SetupStore {
  /** The wizard is on screen. */
  visible = $state(false);
  loaded = $state(false);
  flow = $state<Flow>(initialFlow());
  saved = $state<SetupState>({ ...EMPTY });
  busy = $state(false);
  color = $state<Color>({ ...SETUP_COLOR });

  // step 1
  probe = $state<EngineProbe | null>(null);
  engineError = $state<string | null>(null);
  // step 2
  conflicts = $state<Conflict[]>([]);
  keep = $state<Record<string, boolean>>({});
  closed = $state<string[]>([]);
  closeNote = $state<string | null>(null);
  alwaysClose = $state(true);
  // step 3
  devices = $state<Device[]>([]);
  sizing = $state<AutoSizeReport | null>(null);
  // step 4
  phase = $state<TestPhase>('idle');
  status = $state<Record<DeviceId, TestStatus>>({});
  fixDevice = $state<Device | null>(null);
  fixIndex = $state(0);

  #deps: Deps | null = null;
  #run = 0;
  /** Every conflict listed in this run (closed apps vanish from later scans). */
  #seen: Conflict[] = [];

  get step(): number {
    return this.flow.current;
  }

  get channels(): number {
    return channelCount(this.devices);
  }

  /** Text under each step title in the sidebar. */
  summary(i: number): string {
    const f = this.flow;
    if (!f.done[i]) return STEPS[i].hint;
    switch (STEPS[i].id) {
      case 'engine':
        return this.probe?.source === 'Running' ? 'OpenRGB already running' : 'OpenRGB found and started';
      case 'apps': {
        const kept = this.conflicts.filter((c) => !this.closed.includes(c.app_id)).length;
        return this.closed.length || kept ? `${this.closed.length} closed · ${kept} kept` : 'No other RGB apps running';
      }
      case 'devices':
        return `${this.devices.length} devices · ${this.channels} lighting channels`;
      case 'test':
        return 'Everything responds';
      default:
        return 'Your starting color is set';
    }
  }

  async init(deps: Deps): Promise<Unlisten> {
    this.#deps = deps;
    const off = await deps.events.onSetupNotice((t) => ui.toast(t));
    try {
      this.saved = await deps.api.setupGet();
      this.visible = !this.saved.completed;
    } catch (e) {
      deps.onError?.(e);
    }
    this.loaded = true;
    if (this.visible) void this.enter(0);
    return off;
  }

  /** Settings > Run setup again. */
  restart(): void {
    this.flow = initialFlow();
    this.probe = null;
    this.engineError = null;
    this.closed = [];
    this.closeNote = null;
    this.sizing = null;
    this.phase = 'idle';
    this.status = {};
    this.visible = true;
    void this.enter(0);
  }

  /** Leave without finishing. Nothing is lost: finished steps already took effect. */
  dismiss(): void {
    this.visible = false;
    ui.accentOverride = null;
  }

  #err(e: unknown): string {
    this.#deps?.onError?.(e);
    return typeof e === 'object' && e && 'message' in e ? String((e as { message: unknown }).message) : 'Something went wrong';
  }

  async enter(i: number): Promise<void> {
    this.flow = flowGoto(this.flow, i);
    const id = STEPS[this.flow.current].id;
    if (id === 'engine') await this.runEngine();
    else if (id === 'apps') await this.scanApps();
    else if (id === 'devices') await this.findDevices();
    else if (id === 'test') await this.runTest();
    else ui.accentOverride = this.color;
  }

  canGoto(i: number): boolean {
    return canGoto(this.flow, i);
  }

  async next(): Promise<void> {
    this.flow = complete(this.flow, this.flow.current);
    await this.enter(this.flow.current);
  }

  prev(): void {
    this.flow = flowBack(this.flow);
    void this.enter(this.flow.current);
  }

  // ---- step 1: lighting engine ---------------------------------------------------------------

  async runEngine(): Promise<void> {
    const d = this.#deps;
    if (!d) return;
    this.busy = true;
    this.engineError = null;
    try {
      let p = await d.api.setupEngineProbe();
      if (p.source !== 'Missing' && !p.reachable) p = await d.api.setupStartEngine(false);
      this.probe = p;
    } catch (e) {
      this.engineError = this.#err(e);
      this.probe = await d.api.setupEngineProbe().catch(() => this.probe);
    } finally {
      this.busy = false;
    }
  }

  /** One UAC prompt so OpenRGB may reach motherboard and memory lighting (SMBus). */
  async allowElevated(): Promise<void> {
    const d = this.#deps;
    if (!d) return;
    this.busy = true;
    this.engineError = null;
    try {
      this.probe = await d.api.setupStartEngine(true);
      this.saved = await d.api.setupGet();
    } catch (e) {
      this.engineError = this.#err(e);
    } finally {
      this.busy = false;
    }
  }

  get engineReady(): boolean {
    return !!this.probe?.reachable;
  }

  // ---- step 2: other RGB apps ----------------------------------------------------------------

  async scanApps(): Promise<void> {
    const d = this.#deps;
    if (!d) return;
    this.busy = true;
    try {
      this.conflicts = await d.api.rescanConflicts();
      for (const c of this.conflicts) {
        if (!(c.app_id in this.keep)) this.keep[c.app_id] = defaultKeep(c);
        if (!this.#seen.some((x) => x.app_id === c.app_id)) this.#seen.push(c);
      }
    } catch (e) {
      this.#err(e);
    } finally {
      this.busy = false;
    }
  }

  isKept(c: Conflict): boolean {
    return this.keep[c.app_id] ?? defaultKeep(c);
  }

  get closeTargets(): string[] {
    return closeSelection(this.conflicts, this.keep);
  }

  async closeSelected(): Promise<void> {
    const d = this.#deps;
    if (!d) return;
    this.busy = true;
    this.closeNote = null;
    try {
      for (const id of this.closeTargets) {
        try {
          await d.api.closeConflictingApp(id, false);
          if (!this.closed.includes(id)) this.closed.push(id);
        } catch (e) {
          this.#err(e);
        }
      }
      const before = this.conflicts;
      await this.scanApps();
      const still = this.closeTargets.filter((id) => this.conflicts.some((c) => c.app_id === id));
      if (still.length) {
        const names = before.filter((c) => still.includes(c.app_id)).map((c) => c.name);
        this.closeNote = `${names.join(', ')} still running (a background service keeps it alive). You can close it from Settings with administrator rights.`;
      }
    } finally {
      this.busy = false;
    }
  }

  /** Persists the "always close" choice and moves on. */
  async finishApps(): Promise<void> {
    const d = this.#deps;
    if (d) {
      try {
        const next = withAlwaysClose(this.saved, this.#seen, this.closed, this.alwaysClose);
        if (next !== this.saved) {
          await d.api.setupSet(next);
          this.saved = next;
        }
      } catch (e) {
        this.#err(e);
      }
    }
    await this.next();
  }

  // ---- step 3: find devices ------------------------------------------------------------------

  async findDevices(): Promise<void> {
    const d = this.#deps;
    if (!d) return;
    this.busy = true;
    try {
      await d.api.rescan();
      this.sizing = await d.api.setupAutoSize();
      this.devices = await d.api.listDevices();
    } catch (e) {
      this.#err(e);
    } finally {
      this.busy = false;
    }
  }

  // ---- step 4: light test --------------------------------------------------------------------

  async runTest(): Promise<void> {
    const d = this.#deps;
    if (!d) return;
    const token = ++this.#run;
    if (!this.devices.length) this.devices = await d.api.listDevices().catch(() => []);
    this.phase = 'running';
    this.status = Object.fromEntries(this.devices.map((x) => [x.id, 'wait' as TestStatus]));
    ui.accentOverride = this.color;
    for (const dev of this.devices) {
      if (token !== this.#run) return;
      if (!testable(dev)) {
        this.status[dev.id] = 'skipped';
        continue;
      }
      this.status[dev.id] = 'testing';
      try {
        await d.api.setColor({ Device: dev.id }, this.color);
        await d.api.setBrightness({ Device: dev.id }, 100);
        await pause(220);
        this.status[dev.id] = 'lit';
      } catch (e) {
        this.#err(e);
        this.status[dev.id] = 'skipped';
      }
    }
    if (token === this.#run) this.phase = 'ask';
  }

  somethingDark(): void {
    this.phase = 'pick';
  }

  /** Cycle the device's channels one at a time. */
  async startFix(dev: Device): Promise<void> {
    this.fixDevice = dev;
    this.fixIndex = 0;
    this.compatOn = false;
    this.phase = 'fix';
    await this.#showChannel();
  }

  async #showChannel(): Promise<void> {
    const d = this.#deps;
    const dev = this.fixDevice;
    const z = dev?.zones[this.fixIndex];
    if (!d || !dev || !z) return;
    try {
      await d.api.setColor({ Device: dev.id }, BLACK);
      await d.api.setColor({ Zone: [dev.id, z.id] }, this.color);
    } catch (e) {
      this.#err(e);
    }
  }

  async answerFix(a: FixAnswer): Promise<void> {
    const dev = this.fixDevice;
    if (!dev) return;
    const n = fixNext(this.fixIndex, dev.zones.length, a);
    this.fixIndex = n.index;
    this.phase = n.phase;
    if (n.phase === 'fix') await this.#showChannel();
  }

  /** Compatibility mode was switched on for the device being fixed. */
  compatOn = $state(false);

  /** Some devices ignore per-LED colors; effects then send them one solid color instead. */
  async enableCompat(): Promise<void> {
    const d = this.#deps;
    const dev = this.fixDevice;
    if (!d || !dev) return;
    this.busy = true;
    try {
      await d.api.setCompatStatic(dev.id, true);
      this.compatOn = true;
      await d.api.setColor({ Device: dev.id }, this.color);
      ui.toast('Compatibility mode is on. Effects use one color on this device.');
    } catch (e) {
      this.#err(e);
    } finally {
      this.busy = false;
    }
  }

  /** Write the known state again; the backend bounces Off -> Direct on the first write. */
  async rewrite(): Promise<void> {
    const d = this.#deps;
    const dev = this.fixDevice;
    if (!d || !dev) return;
    this.busy = true;
    try {
      await d.api.setColor({ Device: dev.id }, this.color);
      await d.api.setupReapply([dev.id]);
      await this.#showChannel();
      ui.toast('Sent again. Look at the channel.');
    } catch (e) {
      this.#err(e);
    } finally {
      this.busy = false;
    }
  }

  /** Back to the question with everything lit again. */
  async endFix(): Promise<void> {
    const d = this.#deps;
    if (d) {
      try {
        await d.api.setColor('All', this.color);
      } catch (e) {
        this.#err(e);
      }
    }
    this.fixDevice = null;
    this.devices = (await d?.api.listDevices().catch(() => this.devices)) ?? this.devices;
    this.phase = 'ask';
  }

  // ---- step 5: pick your look ----------------------------------------------------------------

  async pickColor(c: Color): Promise<void> {
    this.color = { ...c };
    ui.accentOverride = this.color;
    try {
      await this.#deps?.api.setColor('All', this.color);
    } catch (e) {
      this.#err(e);
    }
  }

  /** Marks setup complete and closes the wizard. Returns true when it saved. */
  async finish(): Promise<boolean> {
    const d = this.#deps;
    if (!d) return false;
    try {
      const next = { ...(await d.api.setupGet()), completed: true };
      await d.api.setupSet(next);
      this.saved = next;
    } catch (e) {
      this.#err(e);
      return false;
    }
    this.flow = complete(this.flow, this.flow.current);
    this.visible = false;
    ui.accentOverride = null;
    return true;
  }

  /** Remove one app from the always-close list (Settings). */
  async forget(appId: string): Promise<void> {
    const d = this.#deps;
    if (!d) return;
    const next = {
      ...this.saved,
      always_close: this.saved.always_close.filter((x) => x !== appId),
      allow_warned: this.saved.allow_warned.filter((x) => x !== appId)
    };
    try {
      await d.api.setupSet(next);
      this.saved = next;
    } catch (e) {
      this.#err(e);
    }
  }
}

export const setupStore = new SetupStore();
