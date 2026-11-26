// Devices + live state. All color/brightness writes go through a coalescer. Author: Adel Odeh (AO).
import type { StateMap } from '../api';
import { createCoalescer, type Coalescer } from '../coalesce';
import { BLACK, deviceColor, isOff, ledStrip, totalLeds } from '../leds';
import type { Color, Device, DeviceId, DeviceState, Target } from '../types.gen';
import type { Deps, Unlisten } from './deps';

const solid = (c: Color) => ({ Solid: { ...c } });

export class DevicesStore {
  devices = $state<Device[]>([]);
  states = $state<StateMap>({});
  selectedId = $state<DeviceId | null>(null);
  loaded = $state(false);

  #deps: Deps | null = null;
  #co: Coalescer = createCoalescer();
  #prevBrightness = new Map<DeviceId, number>();

  get selected(): Device | null {
    return this.devices.find((d) => d.id === this.selectedId) ?? null;
  }

  get count(): number {
    return this.devices.length;
  }

  get ledTotal(): number {
    return totalLeds(this.devices);
  }

  stateOf(id: DeviceId): DeviceState | undefined {
    return this.states[id];
  }

  colorOf(id: DeviceId, zone: number | null = null): Color {
    const d = this.devices.find((x) => x.id === id);
    return (d && deviceColor(d, this.states[id], zone)) || BLACK;
  }

  /** Mode currently active for a device (state wins over the device list). */
  activeMode(d: Device): number | null {
    return this.states[d.id]?.mode ?? d.active_mode;
  }

  isOn(d: Device): boolean {
    return !isOff(d, this.states[d.id]);
  }

  strip(d: Device, max = 64): Color[] | null {
    return ledStrip(d, this.states[d.id], max);
  }

  /** Accent color for the ambient glow: the selected device's current color. */
  get accent(): Color | null {
    const d = this.selected ?? this.devices[0];
    if (!d) return null;
    return deviceColor(d, this.states[d.id]);
  }

  async init(deps: Deps): Promise<Unlisten> {
    this.#deps = deps;
    this.#co.dispose();
    this.#co = createCoalescer({ onError: (e) => deps.onError?.(e) });
    const offs = await Promise.all([
      deps.events.onDevicesChanged((list) => this.setDevices(list)),
      deps.events.onStateChanged((e) => {
        this.states[e.id] = e.state;
      }),
      deps.events.onDeviceAvailability((e) => {
        const d = this.devices.find((x) => x.id === e.id);
        if (d) d.available = e.available;
      })
    ]);
    try {
      const [list, st] = await Promise.all([deps.api.listDevices(), deps.api.getState()]);
      this.states = st;
      this.setDevices(list);
    } catch (e) {
      deps.onError?.(e);
    }
    this.loaded = true;
    return () => {
      offs.forEach((f) => f());
      this.#co.dispose();
    };
  }

  setDevices(list: Device[]): void {
    this.devices = list;
    if (!list.some((d) => d.id === this.selectedId)) this.selectedId = list[0]?.id ?? null;
  }

  /** Replaces one device (after a zone resize) without touching selection. */
  replaceDevice(d: Device): void {
    const i = this.devices.findIndex((x) => x.id === d.id);
    if (i >= 0) this.devices[i] = d;
  }

  select(id: DeviceId): void {
    this.selectedId = id;
  }

  async rescan(): Promise<void> {
    try {
      await this.#deps?.api.rescan();
    } catch (e) {
      this.#deps?.onError?.(e);
    }
  }

  #ensureState(id: DeviceId): DeviceState | undefined {
    const d = this.devices.find((x) => x.id === id);
    if (!d) return undefined;
    if (!this.states[id]) {
      this.states[id] = {
        mode: d.active_mode,
        mode_params: null,
        brightness: 100,
        zones: d.zones.map((z) => ({ zone: z.id, color: solid(BLACK) }))
      };
    }
    return this.states[id];
  }

  /** Optimistic local update + coalesced backend write (<=30/s). */
  setColor(id: DeviceId, color: Color, zone: number | null = null): void {
    const st = this.#ensureState(id);
    if (!st) return;
    for (const z of st.zones) if (zone === null || z.zone === zone) z.color = solid(color);
    const d = this.devices.find((x) => x.id === id);
    if (d && st.mode !== null && d.modes.find((m) => m.index === st.mode)?.name.toLowerCase() === 'off') {
      st.mode = d.modes.find((m) => m.name.toLowerCase() === 'static')?.index ?? st.mode;
    }
    const target: Target = zone === null ? { Device: id } : { Zone: [id, zone] };
    const c = { ...color };
    this.#co.submit(`c:${id}:${zone ?? '*'}`, () => this.#deps!.api.setColor(target, c));
  }

  commitColor(id: DeviceId, zone: number | null = null): void {
    this.#co.flush(`c:${id}:${zone ?? '*'}`);
  }

  setBrightness(id: DeviceId, value: number): void {
    const st = this.#ensureState(id);
    if (!st) return;
    const v = Math.max(0, Math.min(100, Math.round(value)));
    st.brightness = v;
    this.#co.submit(`b:${id}`, () => this.#deps!.api.setBrightness({ Device: id }, v));
  }

  commitBrightness(id: DeviceId): void {
    this.#co.flush(`b:${id}`);
  }

  /** Switches a device off (brightness 0) or restores its previous brightness. */
  toggle(id: DeviceId): void {
    const d = this.devices.find((x) => x.id === id);
    const st = this.#ensureState(id);
    if (!d || !st) return;
    if (isOff(d, st)) {
      if (st.mode !== null && d.modes.find((m) => m.index === st.mode)?.name.toLowerCase() === 'off') {
        const idx = d.modes.find((m) => m.name.toLowerCase() === 'static')?.index;
        if (idx !== undefined) this.setMode(id, idx);
      }
      this.setBrightness(id, st.brightness > 0 ? st.brightness : this.#prevBrightness.get(id) || 100);
    } else {
      this.#prevBrightness.set(id, st.brightness);
      this.setBrightness(id, 0);
    }
    this.commitBrightness(id);
  }

  setMode(id: DeviceId, modeIndex: number, speed?: number): void {
    const d = this.devices.find((x) => x.id === id);
    const st = this.#ensureState(id);
    const m = d?.modes.find((x) => x.index === modeIndex);
    if (!d || !st || !m) return;
    const params = {
      speed: speed ?? st.mode_params?.speed ?? m.speed?.value ?? null,
      brightness: m.brightness?.value ?? null,
      direction: m.direction,
      colors: m.colors
    };
    st.mode = modeIndex;
    st.mode_params = params;
    this.#co.submit(`m:${id}`, () => this.#deps!.api.setMode(id, modeIndex, params));
    this.#co.flush(`m:${id}`);
  }

  /** Speed tweak for the active mode; coalesced. */
  setSpeed(id: DeviceId, speed: number): void {
    const d = this.devices.find((x) => x.id === id);
    const mode = d ? this.activeMode(d) : null;
    if (mode === null || mode === undefined) return;
    const st = this.states[id];
    const m = d!.modes.find((x) => x.index === mode);
    if (!st || !m) return;
    const params = {
      speed,
      brightness: m.brightness?.value ?? null,
      direction: m.direction,
      colors: st.mode_params?.colors ?? m.colors
    };
    st.mode_params = params;
    this.#co.submit(`m:${id}`, () => this.#deps!.api.setMode(id, mode, params));
  }

  commitMode(id: DeviceId): void {
    this.#co.flush(`m:${id}`);
  }

  /** Sync: push one color + brightness to some devices, or to all. */
  async applyTo(ids: DeviceId[] | 'all', color: Color, brightness: number): Promise<boolean> {
    const deps = this.#deps;
    if (!deps) return false;
    const targets: Target[] = ids === 'all' ? ['All'] : ids.map((id) => ({ Device: id }));
    try {
      for (const t of targets) {
        await deps.api.setColor(t, color);
        await deps.api.setBrightness(t, brightness);
      }
      const list = ids === 'all' ? this.devices.map((d) => d.id) : ids;
      for (const id of list) {
        const st = this.#ensureState(id);
        if (!st) continue;
        for (const z of st.zones) z.color = solid(color);
        st.brightness = brightness;
      }
      return true;
    } catch (e) {
      deps.onError?.(e);
      return false;
    }
  }
}

export const devicesStore = new DevicesStore();
