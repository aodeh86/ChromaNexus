// In-memory implementation of `Api` for browser development. Author: Adel Odeh (AO).
// `?openrgb=missing` in the URL simulates a PC without OpenRGB.
// `?conflict=1` simulates a running vendor app that conflicts with the mouse.

import type { Api, EventHandlers, StateMap, UpdateInfo } from './api';
import { EFFECT_CATALOG } from './effects';
import { mockBuiltinScenes } from './mock-scenes';
import type { CloseReport, ClosePreview, Conflict, ConflictSettings } from './conflicts.gen';
import type { AutoSizeReport, EngineProbe, PawnioStatus, SetupState } from './setup.gen';
import type {
  ApplyReport,
  AvailabilityEvent,
  BackendStatus,
  BackendStatusEvent,
  Color,
  ColorSpec,
  Device,
  DeviceId,
  DeviceState,
  DeviceType,
  Mode,
  ModeParams,
  EffectRef,
  Profile,
  ProfileAppliedEvent,
  ProfileMeta,
  Settings,
  StateChangedEvent,
  Target,
  Zone,
  ZoneKind
} from './types.gen';

type Handler<T> = (payload: T) => void;

class Emitter {
  private map = new Map<string, Set<Handler<never>>>();
  on<T>(name: string, cb: Handler<T>): Promise<() => void> {
    const set = this.map.get(name) ?? new Set();
    set.add(cb as Handler<never>);
    this.map.set(name, set);
    return Promise.resolve(() => set.delete(cb as Handler<never>));
  }
  emit<T>(name: string, payload: T): void {
    this.map.get(name)?.forEach((cb) => (cb as Handler<T>)(payload));
  }
}

const c = (r: number, g: number, b: number): Color => ({ r, g, b });
const VIOLET = c(123, 92, 255);

function modes(): Mode[] {
  const base = {
    flags: 0,
    direction: null,
    color_mode: 'ModeSpecific' as const,
    colors: [] as Color[],
    colors_min_max: [1, 2] as [number, number]
  };
  return [
    { ...base, index: 0, name: 'Static', speed: null, brightness: null },
    { ...base, index: 1, name: 'Breathe', speed: { min: 0, max: 100, value: 40 }, brightness: null },
    { ...base, index: 2, name: 'Wave', speed: { min: 0, max: 100, value: 55 }, brightness: null, direction: 0 },
    { ...base, index: 3, name: 'Off', speed: null, brightness: null, color_mode: 'None' as const }
  ];
}

function zone(id: number, name: string, count: number, kind: ZoneKind = 'Linear', resizable: [number, number] | null = null): Zone {
  return {
    id,
    name,
    kind,
    resizable,
    leds: Array.from({ length: count }, (_, i) => ({ index: i, name: `${name} ${i + 1}`, pos: null }))
  };
}

function device(
  key: string,
  backend: string,
  kind: DeviceType,
  name: string,
  vendor: string,
  zones: Zone[],
  extra: Partial<Device> = {}
): Device {
  return {
    id: `${backend}:${key}`,
    backend,
    name,
    vendor,
    kind,
    description: name,
    location: `mock://${key}`,
    hw: { vid: null, pid: null, serial: null, hid_path: null },
    zones,
    led_count: zones.reduce((n, z) => n + z.leds.length, 0),
    modes: modes(),
    active_mode: 0,
    caps: { per_led: true, per_zone: zones.length > 1, hw_brightness: false, modes: true },
    available: true,
    also_seen_in: [],
    ...extra
  };
}

function demoDevices(openrgb: boolean): Device[] {
  const list: Device[] = [];
  if (openrgb) {
    list.push(
      device('mb', 'openrgb', 'Motherboard', 'ASUS ROG Strix Z790-E', 'ASUS', [
        zone(0, 'Rear I/O', 10),
        zone(1, 'PCH', 8),
        zone(2, 'ARGB header 1', 12, 'Linear', [1, 120]),
        zone(3, 'ARGB header 2', 0, 'Linear', [1, 120])
      ]),
      device('ram', 'openrgb', 'Dram', 'G.Skill Trident Z5 \u00b7 2 sticks', 'G.Skill', [
        zone(0, 'Stick 1', 8),
        zone(1, 'Stick 2', 8)
      ]),
      device('gpu', 'openrgb', 'Gpu', 'MSI RTX 4080 Super', 'MSI', [zone(0, 'Shroud', 10), zone(1, 'Backplate', 6)]),
      device('aio', 'openrgb', 'Cooler', 'Corsair AIO + 3 fans', 'Corsair', [
        zone(0, 'Pump', 16, 'Single'),
        zone(1, 'Fan 1', 16),
        zone(2, 'Fan 2', 16),
        zone(3, 'Fan 3', 16)
      ]),
      device('kb', 'openrgb', 'Keyboard', 'Razer BlackWidow V4', 'Razer', [
        zone(0, 'Keys', 110, { Matrix: { w: 22, h: 5 } })
      ])
    );
  }
  list.push(
    device('mouse', 'dynlight', 'Mouse', 'Logitech G502 X Plus', 'Logitech', [zone(0, 'Body', 8)], {
      caps: { per_led: true, per_zone: false, hw_brightness: true, modes: false },
      modes: [],
      active_mode: null
    })
  );
  return list;
}

const solid = (color: Color): ColorSpec => ({ Solid: color });

function freshState(d: Device, color: Color, brightness: number): DeviceState {
  return {
    mode: d.active_mode,
    mode_params: null,
    brightness,
    zones: d.zones.map((z) => ({ zone: z.id, color: solid(color) }))
  };
}

function matchKey(d: Device) {
  return { device_id: d.id, name: d.name, vendor: d.vendor, hw: d.hw, location: d.location };
}

const SEEDS: Array<[string, Color, number]> = [
  ['After Dark', VIOLET, 78],
  ['Daylight', c(255, 244, 229), 100],
  ['Ember', c(255, 90, 40), 62],
  ['Ocean', c(0, 199, 255), 70]
];

export interface MockOptions {
  missingOpenRgb?: boolean;
  /** Simulate a running vendor app that conflicts with the mouse. */
  conflict?: boolean;
  /** The first close attempt cannot stop the service without administrator rights. */
  closeNeedsAdmin?: boolean;
  /** What the update check finds: an update (default), nothing (`null`), or a failure (`'error'`). */
  update?: UpdateInfo | null | 'error';
}

export const MOCK_VERSION = '0.1.2';

const DEMO_UPDATE: UpdateInfo = {
  version: '0.2.0',
  notes: [
    'Faster device scan.',
    'New scenes for racing and ambient lighting.',
    'Fixes a rare crash when a USB device is unplugged during an effect.'
  ].join('\n'),
  date: '2026-12-01T10:00:00Z'
};

const DEMO_CONFLICT: Conflict = {
  app_id: 'steelseries_gg',
  name: 'SteelSeries GG',
  running_processes: ['SteelSeriesGG.exe', 'SteelSeriesGGClient.exe'],
  running_services: ['SteelSeriesGGUpdateServiceProxy'],
  affected_devices: ['dynlight:mouse'],
  severity: 'Block',
  fix: { kind: 'CloseApp', text: 'Quit SteelSeries GG from the tray, or yield the mouse to it.' },
  closable: true,
  warnings: ['Audio routed through Sonar will stop. Closing SteelSeries GG also closes Sonar and removes its virtual audio devices until GG is started again.'],
  bios_reinstall: null,
  reinstall_likely: false,
  windows_auto_install_hint: null
};

export function createMock(options: MockOptions = {}): { api: Api; events: EventHandlers } {
  const missing =
    options.missingOpenRgb ??
    (typeof location !== 'undefined' && new URLSearchParams(location.search).get('openrgb') === 'missing');
  const withConflict =
    options.conflict ??
    (typeof location !== 'undefined' && new URLSearchParams(location.search).get('conflict') === '1');
  let conflicts: Conflict[] = withConflict ? [structuredClone(DEMO_CONFLICT)] : [];
  let cSettings: ConflictSettings = { rules: [], auto_yield: true, dismissed: [] };
  const needsAdmin =
    options.closeNeedsAdmin ??
    (typeof location !== 'undefined' && new URLSearchParams(location.search).get('admin') === '1');
  let adminGranted = false;
  const closable = (appId: string): Conflict => {
    const c = conflicts.find((x) => x.app_id === appId);
    if (!c) throw { code: 'unknown_app', message: `unknown app '${appId}'` };
    if (!c.closable) throw { code: 'not_closable', message: `${c.name} cannot be closed from Chroma Nexus` };
    return c;
  };
  // `?setup=1` shows the first-run wizard in the browser preview.
  let setup: SetupState = {
    completed: !(typeof location !== 'undefined' && new URLSearchParams(location.search).has('setup')),
    smbus_elevated: false,
    always_close: [],
    allow_warned: []
  };
  let started = false;
  // `?pawnio=missing` previews the missing-driver card.
  let pawnio: PawnioStatus =
    typeof location !== 'undefined' && new URLSearchParams(location.search).get('pawnio') === 'missing'
      ? { installed: false, running: false }
      : { installed: true, running: true };
  const probe = (): EngineProbe => ({
    source: missing ? 'Missing' : 'Bundled',
    path: missing ? null : 'C:\Program Files\Chroma Nexus\resources\openrgb\OpenRGB.exe',
    reachable: !missing && started,
    ours: !missing && started,
    can_elevate: !missing
  });
  const em = new Emitter();
  let devices = demoDevices(!missing);
  const states: StateMap = {};
  for (const d of devices) states[d.id] = freshState(d, VIOLET, 78);

  let openrgbStatus: BackendStatus = missing
    ? { Unavailable: { reason: 'OpenRGB was not found on this PC.', hint: 'InstallOpenRgb' } }
    : { Connected: { detail: 'connected' } };
  const dynStatus: BackendStatus = { Connected: { detail: 'foreground' } };

  const now = () => new Date().toISOString();
  const profiles = new Map<string, Profile>();
  const compat = new Set<string>();
  let activeEffect: EffectRef | null = null;
  let favorites: string[] = [];
  const setEffect = (e: EffectRef | null) => {
    activeEffect = e ? structuredClone(e) : null;
    em.emit<EffectRef | null>('effect://changed', activeEffect ? structuredClone(activeEffect) : null);
  };
  const snapshot = (name: string, created?: string): Profile => ({
    schema: 1,
    name,
    created: created ?? now(),
    modified: now(),
    global_brightness: 100,
    effect: activeEffect ? structuredClone(activeEffect) : null,
    devices: devices.map((d) => ({ match_key: matchKey(d), state: structuredClone(states[d.id]) }))
  });
  if (!missing) {
    for (const [name, color, br] of SEEDS) {
      const saved = structuredClone(states);
      for (const d of devices) states[d.id] = freshState(d, color, br);
      profiles.set(name, snapshot(name));
      for (const k of Object.keys(saved)) states[k] = saved[k];
    }
  }

  let settings: Settings = {
    start_minimized: false,
    autostart: true,
    apply_last_on_boot: true,
    last_profile: missing ? null : 'After Dark',
    openrgb: { host: '127.0.0.1', port: 6742, auto_launch: true, exe_path: null },
    prefer_backend: ['openrgb', 'dynlight'],
    destroy_webview_when_hidden: true,
    skin_color: VIOLET,
    auto_update: true,
    last_update_check: 0,
    audio_source: 'auto'
  };

  const emitState = (id: DeviceId) =>
    em.emit<StateChangedEvent>('state://changed', { id, state: structuredClone(states[id]) });

  const targets = (t: Target): Array<{ d: Device; zone: number | null }> => {
    if (t === 'All') return devices.map((d) => ({ d, zone: null }));
    if ('Device' in t) return devices.filter((d) => d.id === t.Device).map((d) => ({ d, zone: null }));
    const [id, z] = t.Zone;
    return devices.filter((d) => d.id === id).map((d) => ({ d, zone: z }));
  };

  const excluded = (): DeviceId[] => {
    const out = new Set<DeviceId>();
    for (const r of cSettings.rules) if (typeof r === 'object' && 'Device' in r) out.add(r.Device);
    for (const c of conflicts) {
      const rule = cSettings.rules.find((r) => typeof r === 'object' && 'App' in r && r.App.app_id === c.app_id);
      const mode = rule && 'App' in rule ? rule.App.mode : null;
      if (mode === 'Ignore') continue;
      if (mode === 'YieldDevices' || (cSettings.auto_yield && c.severity === 'Block')) c.affected_devices.forEach((d) => out.add(d));
    }
    return [...out];
  };
  const emitConflicts = () => em.emit<Conflict[]>('conflicts://changed', structuredClone(conflicts));
  const visible = (): Conflict[] =>
    conflicts.filter(
      (c) =>
        !cSettings.dismissed.includes(c.app_id) &&
        !cSettings.rules.some((r) => typeof r === 'object' && 'App' in r && r.App.app_id === c.app_id && r.App.mode === 'Ignore')
    );

  const meta = (p: Profile): ProfileMeta => ({ name: p.name, modified: p.modified, device_count: p.devices.length });
  const staticIndex = (d: Device) => d.modes.find((m) => m.name === 'Static')?.index ?? null;

  const api: Api = {
    listDevices: async () => structuredClone(devices),
    rescan: async () => {
      em.emit('devices://changed', structuredClone(devices));
    },
    backendStatus: async () => [
      ['openrgb', openrgbStatus],
      ['dynlight', dynStatus]
    ],
    setColor: async (target, color) => {
      for (const { d, zone } of targets(target)) {
        const st = states[d.id];
        for (const z of st.zones) if (zone === null || z.zone === zone) z.color = solid(color);
        const off = d.modes.find((m) => m.index === st.mode)?.name === 'Off';
        if (off) st.mode = staticIndex(d);
        emitState(d.id);
      }
    },
    setLedColors: async (id, zone, colors) => {
      const d = devices.find((x) => x.id === id);
      if (!d) return;
      const st = states[id];
      for (const z of st.zones) if (zone === null || z.zone === zone) z.color = { PerLed: colors };
      emitState(id);
    },
    setBrightness: async (target, value) => {
      if (target === 'All' && value === 0 && activeEffect) setEffect(null);
      for (const { d } of targets(target)) {
        states[d.id].brightness = Math.max(0, Math.min(100, Math.round(value)));
        emitState(d.id);
      }
    },
    setMode: async (id, mode, params: ModeParams) => {
      const st = states[id];
      if (!st) return;
      st.mode = mode;
      st.mode_params = params;
      emitState(id);
    },
    getState: async () => structuredClone(states),
    listProfiles: async () => [...profiles.values()].map(meta),
    loadProfile: async (name) => {
      const p = profiles.get(name);
      if (!p) throw { code: 'not_found', message: `Scene "${name}" not found` };
      return structuredClone(p);
    },
    saveProfile: async (name) => {
      profiles.set(name, snapshot(name, profiles.get(name)?.created));
    },
    applyProfile: async (name): Promise<ApplyReport> => {
      const p = profiles.get(name);
      if (!p) throw { code: 'not_found', message: `Scene "${name}" not found` };
      let applied = 0;
      const missingKeys = [];
      for (const pd of p.devices) {
        const d = devices.find((x) => x.id === pd.match_key.device_id);
        if (d) {
          states[d.id] = structuredClone(pd.state);
          emitState(d.id);
          applied++;
        } else missingKeys.push(pd.match_key);
      }
      if (p.effect) {
        setEffect(p.effect);
        applied = Math.max(applied, devices.length);
      } else if (activeEffect) setEffect(null);
      const report = { applied, missing: missingKeys };
      settings = { ...settings, last_profile: name };
      em.emit<ProfileAppliedEvent>('profile://applied', { name, report });
      return report;
    },
    deleteProfile: async (name) => {
      profiles.delete(name);
    },
    renameProfile: async (from, to) => {
      const p = profiles.get(from);
      if (!p) return;
      if (profiles.has(to)) throw { code: 'exists', message: `A scene named "${to}" already exists` };
      profiles.delete(from);
      profiles.set(to, { ...p, name: to, modified: now() });
      if (settings.last_profile === from) settings = { ...settings, last_profile: to };
    },
    importProfile: async (path) => {
      const base = path.split(/[\\/]/).pop()?.replace(/\.json$/i, '') || 'Imported';
      const p = snapshot(base);
      profiles.set(base, p);
      return meta(p);
    },
    exportProfile: async () => {},
    getSettings: async () => structuredClone(settings),
    setSettings: async (s) => {
      settings = structuredClone(s);
    },
    openrgbLocate: async () => (missing ? null : 'C:\\Program Files\\OpenRGB\\OpenRGB.exe'),
    openrgbLaunch: async () => {
      openrgbStatus = 'Connecting';
      em.emit<BackendStatusEvent>('backend://status', { backend: 'openrgb', status: openrgbStatus });
      await new Promise((r) => setTimeout(r, 700));
      openrgbStatus = { Connected: { detail: 'connected' } };
      em.emit<BackendStatusEvent>('backend://status', { backend: 'openrgb', status: openrgbStatus });
    },
    listEffects: async () => [],
    listConflicts: async () => structuredClone(visible()),
    rescanConflicts: async () => {
      emitConflicts();
      return structuredClone(conflicts);
    },
    getConflictSettings: async () => structuredClone(cSettings),
    setConflictSettings: async (s) => {
      cSettings = structuredClone(s);
      emitConflicts();
    },
    dismissConflict: async (appId) => {
      if (!cSettings.dismissed.includes(appId)) cSettings = { ...cSettings, dismissed: [...cSettings.dismissed, appId] };
      emitConflicts();
    },
    listExcluded: async () => excluded(),
    previewCloseConflictingApp: async (appId): Promise<ClosePreview> => {
      const c = closable(appId);
      return {
        app_id: c.app_id,
        name: c.name,
        closable: c.closable,
        processes: [...c.running_processes],
        services: c.running_services.map((s) => ({ name: s, display: s })),
        kept_services: [],
        warnings: [...c.warnings]
      };
    },
    closeConflictingApp: async (appId, includeServices): Promise<CloseReport> => {
      const c = closable(appId);
      const report: CloseReport = {
        killed: [...c.running_processes],
        stopped_services: [],
        failed: [],
        needs_admin: false
      };
      c.running_processes = [];
      if (includeServices && c.running_services.length) {
        if (needsAdmin && !adminGranted) {
          report.failed = c.running_services.map((s) => [s, 'access denied']);
          report.needs_admin = true;
        } else {
          report.stopped_services = [...c.running_services];
          c.running_services = [];
        }
      }
      if (!c.running_processes.length && !c.running_services.length) conflicts = conflicts.filter((x) => x !== c);
      emitConflicts();
      return report;
    },
    closeConflictingAppElevated: async (appId): Promise<CloseReport> => {
      const c = closable(appId);
      adminGranted = true;
      const report: CloseReport = { killed: [], stopped_services: [...c.running_services], failed: [], needs_admin: false };
      c.running_services = [];
      if (!c.running_processes.length) conflicts = conflicts.filter((x) => x !== c);
      emitConflicts();
      return report;
    },
    setupGet: async () => structuredClone(setup),
    setupSet: async (s) => {
      setup = structuredClone(s);
    },
    setupEngineProbe: async (): Promise<EngineProbe> => probe(),
    setupStartEngine: async (elevated): Promise<EngineProbe> => {
      if (missing) throw { code: 'not_found', message: 'OpenRGB.exe not found' };
      started = true;
      if (elevated) setup = { ...setup, smbus_elevated: true };
      return probe();
    },
    setupAutoSize: async (): Promise<AutoSizeReport> => {
      const report: AutoSizeReport = { sized: [], failed: [] };
      for (const d of devices)
        for (const z of d.zones) {
          if (!z.resizable || z.leds.length > 0) continue;
          const size = Math.max(z.resizable[0], Math.min(z.resizable[1], 120));
          z.leds = Array.from({ length: size }, (_, i) => ({ index: i, name: `${z.name} ${i + 1}`, pos: null }));
          d.led_count = d.zones.reduce((t, x) => t + x.leds.length, 0);
          report.sized.push({ device: d.id, zone: z.id, name: `${d.name} / ${z.name}`, size });
        }
      return report;
    },
    setupReapply: async () => {},
    pawnioStatus: async (): Promise<PawnioStatus> => ({ ...pawnio }),
    pawnioInstall: async (): Promise<PawnioStatus> => {
      await new Promise((r) => setTimeout(r, 600));
      pawnio = { installed: true, running: true };
      return { ...pawnio };
    },
    exportDiagnostics: async (path) => path,
    appVersion: async () => MOCK_VERSION,
    checkUpdate: async () => {
      await new Promise((r) => setTimeout(r, 400));
      const u = options.update === undefined ? DEMO_UPDATE : options.update;
      if (u === 'error') throw { code: 'update', message: 'Could not reach the update server' };
      return u ? structuredClone(u) : null;
    },
    installUpdate: async (onProgress) => {
      const total = 12_000_000;
      for (let done = 0; done < total; done += 1_500_000) {
        onProgress({ done, total });
        await new Promise((r) => setTimeout(r, 120));
      }
      onProgress({ done: total, total });
    },
    listAudioOutputs: async () => ({
      outputs: [
        { id: 'spk', name: 'Speakers (Realtek Audio)', is_default: true },
        { id: 'sonar-gaming', name: 'SteelSeries Sonar - Gaming (SteelSeries Sonar Virtual Audio Device)', is_default: false }
      ],
      resolved_id: settings.audio_source === 'default' ? 'spk' : settings.audio_source === 'auto' ? 'sonar-gaming' : settings.audio_source
    }),
    getAudioSource: async () => settings.audio_source,
    setAudioSource: async (value) => {
      settings = { ...settings, audio_source: value };
    },
    audioMeter: async () => {},
    audioLevels: async () => ({ level: 0.35 + 0.3 * Math.sin(Date.now() / 400), status: 'active' }),
    effectCatalog: async () => structuredClone(EFFECT_CATALOG),
    startEffect: async (id, params) => {
      if (!EFFECT_CATALOG.some((e) => e.id === id)) throw { code: 'not_found', message: `unknown effect '${id}'` };
      setEffect({ id, params: structuredClone(params) });
      return params.targets ? params.targets.length : devices.length;
    },
    stopEffect: async () => setEffect(null),
    getEffect: async () => (activeEffect ? structuredClone(activeEffect) : null),
    listBuiltinScenes: async () => structuredClone(mockBuiltinScenes()),
    getFavorites: async () => [...favorites],
    setFavorite: async (key, on) => {
      favorites = favorites.filter((k) => k !== key);
      if (on && key.trim()) favorites.push(key.trim());
      return [...favorites];
    },
    applyBuiltinScene: async (name): Promise<ApplyReport> => {
      const s = mockBuiltinScenes().find((x) => x.name === name);
      if (!s) throw { code: 'not_found', message: `Built-in scene "${name}" not found` };
      setEffect(s.effect);
      const report = { applied: devices.length, missing: [] };
      settings = { ...settings, last_profile: `builtin:${name}` };
      em.emit<ProfileAppliedEvent>('profile://applied', { name: `builtin:${name}`, report });
      return report;
    },
    updateEffectParams: async (params) => {
      if (!activeEffect) throw { code: 'not_found', message: 'no effect is running' };
      setEffect({ id: activeEffect.id, params: structuredClone(params) });
    },
    listCompatDevices: async () => [...compat],
    setCompatStatic: async (id, enabled) => {
      if (enabled) compat.add(id);
      else compat.delete(id);
    },
    duplicateBuiltinScene: async (name, newName, params) => {
      const s = mockBuiltinScenes().find((x) => x.name === name);
      if (!s) throw { code: 'not_found', message: `Built-in scene "${name}" not found` };
      const base = (newName ?? s.name).trim() || s.name;
      let unique = base;
      for (let n = 2; profiles.has(unique); n++) unique = `${base} (${n})`;
      const p: Profile = { schema: 1, name: unique, created: now(), modified: now(), global_brightness: 100, devices: [], effect: structuredClone(params ? { ...s.effect, params } : s.effect) };
      profiles.set(unique, p);
      return meta(p);
    },
    listSceneEffects: async () => [...profiles.values()].filter((p) => p.effect).map((p): [string, EffectRef] => [p.name, structuredClone(p.effect as EffectRef)]),
    resizeZone: async (id, zoneId, size) => {
      const d = devices.find((x) => x.id === id);
      const z = d?.zones.find((x) => x.id === zoneId);
      if (!d || !z) throw { code: 'not_found', message: 'Zone not found' };
      if (!z.resizable) throw { code: 'not_resizable', message: 'This zone has a fixed size' };
      const n = Math.max(z.resizable[0], Math.min(z.resizable[1], Math.round(size)));
      z.leds = Array.from({ length: n }, (_, i) => ({ index: i, name: `${z.name} ${i + 1}`, pos: null }));
      d.led_count = d.zones.reduce((t, x) => t + x.leds.length, 0);
      const zs = states[id]?.zones.find((x) => x.zone === zoneId);
      if (zs && 'PerLed' in zs.color) zs.color = solid(zs.color.PerLed[0] ?? c(0, 0, 0));
      return structuredClone(d);
    }
  };

  const events: EventHandlers = {
    onDevicesChanged: (cb) => em.on('devices://changed', cb),
    onBackendStatus: (cb) => em.on('backend://status', cb),
    onDeviceAvailability: (cb) => em.on<AvailabilityEvent>('device://availability', cb),
    onStateChanged: (cb) => em.on('state://changed', cb),
    onProfileApplied: (cb) => em.on('profile://applied', cb),
    onConflictsChanged: (cb) => em.on('conflicts://changed', cb),
    onEffectChanged: (cb) => em.on('effect://changed', cb),
    onSetupNotice: (cb) => em.on('setup://notice', cb)
  };

  return { api, events };
}
