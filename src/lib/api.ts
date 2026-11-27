// Typed wrappers over Tauri commands and events. Author: Adel Odeh (AO).

import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import type {
  ApiError,
  ApplyReport,
  AvailabilityEvent,
  BackendStatus,
  BackendStatusEvent,
  Color,
  ColorSpec,
  Device,
  DeviceId,
  DeviceState,
  EffectMeta,
  ModeParams,
  Profile,
  ProfileAppliedEvent,
  ProfileMeta,
  Settings,
  StateChangedEvent,
  Target
} from './types.gen';

import type { CloseReport, ClosePreview, Conflict, ConflictSettings } from './conflicts.gen';

import type { BuiltinScene, EffectInfo, EffectParams } from './effects.gen';
import type { EffectRef } from './types.gen';

import type { AudioLevel, AudioOutputs } from './audio.gen';

import type { AutoSizeReport, EngineProbe, PawnioStatus, SetupState } from './setup.gen';

export type { BuiltinScene, EffectInfo, EffectParams, EffectRef };
export type { AudioLevel, AudioOutputs };
export type { ApiError, AutoSizeReport, CloseReport, ClosePreview, Conflict, ConflictSettings, EngineProbe, PawnioStatus, SetupState };

export type StateMap = Record<DeviceId, DeviceState>;

/** A newer release found by the updater. */
export interface UpdateInfo {
  version: string;
  notes: string | null;
  date: string | null;
}

/** Download progress; `total` is null when the server sends no length. */
export interface UpdateProgress {
  done: number;
  total: number | null;
}

/** Interface implemented by both the real Tauri API and `api.mock.ts`. */
export interface Api {
  listDevices(): Promise<Device[]>;
  rescan(): Promise<void>;
  backendStatus(): Promise<Array<[string, BackendStatus]>>;
  setColor(target: Target, color: Color): Promise<void>;
  setLedColors(device: DeviceId, zone: number | null, colors: Color[]): Promise<void>;
  setBrightness(target: Target, value: number): Promise<void>;
  setMode(device: DeviceId, mode: number, params: ModeParams): Promise<void>;
  resizeZone(device: DeviceId, zone: number, size: number): Promise<Device>;
  getState(): Promise<StateMap>;
  listProfiles(): Promise<ProfileMeta[]>;
  loadProfile(name: string): Promise<Profile>;
  saveProfile(name: string): Promise<void>;
  applyProfile(name: string): Promise<ApplyReport>;
  deleteProfile(name: string): Promise<void>;
  renameProfile(from: string, to: string): Promise<void>;
  importProfile(path: string): Promise<ProfileMeta>;
  exportProfile(name: string, path: string): Promise<void>;
  getSettings(): Promise<Settings>;
  setSettings(settings: Settings): Promise<void>;
  openrgbLocate(): Promise<string | null>;
  openrgbLaunch(): Promise<void>;
  listEffects(): Promise<EffectMeta[]>;
  listConflicts(): Promise<Conflict[]>;
  rescanConflicts(): Promise<Conflict[]>;
  getConflictSettings(): Promise<ConflictSettings>;
  setConflictSettings(settings: ConflictSettings): Promise<void>;
  dismissConflict(appId: string): Promise<void>;
  /** Devices the engine does not write to (conflict or exclusion rule). */
  listExcluded(): Promise<DeviceId[]>;
  /** What "Close app" would end right now: processes, services, warnings. */
  previewCloseConflictingApp(appId: string): Promise<ClosePreview>;
  /** Close a known app. Only `appId` is sent; the backend derives the targets. */
  closeConflictingApp(appId: string, includeServices: boolean): Promise<CloseReport>;
  /** Stop the app's services with administrator rights (shows the UAC prompt). */
  closeConflictingAppElevated(appId: string): Promise<CloseReport>;
  /** Sound outputs for the audio source picker, and the one the current choice resolves to. */
  listAudioOutputs(): Promise<AudioOutputs>;
  getAudioSource(): Promise<string>;
  /** `auto`, `default` or an endpoint id. Saved and applied to a running capture. */
  setAudioSource(value: string): Promise<void>;
  /** Hold or release the audio feed for the level meter. */
  audioMeter(on: boolean): Promise<void>;
  audioLevels(): Promise<AudioLevel>;
  /** Software effects. */
  effectCatalog(): Promise<EffectInfo[]>;
  /** Start or replace the effect; resolves with the number of devices it drives. */
  startEffect(id: string, params: EffectParams): Promise<number>;
  stopEffect(): Promise<void>;
  getEffect(): Promise<EffectRef | null>;
  listBuiltinScenes(): Promise<BuiltinScene[]>;
  /** Starred scene keys: `builtin:<name>` or a saved scene name. */
  getFavorites(): Promise<string[]>;
  /** Star or unstar a scene; resolves with the new list. */
  setFavorite(key: string, on: boolean): Promise<string[]>;
  applyBuiltinScene(name: string): Promise<ApplyReport>;
  /** Copy a built-in scene into the user's scenes. */
  duplicateBuiltinScene(name: string, newName?: string | null, params?: EffectParams | null): Promise<ProfileMeta>;
  /** Change speed/brightness of the running effect without restarting it. */
  updateEffectParams(params: EffectParams): Promise<void>;
  /** Devices with compatibility mode (one solid color per effect frame) on. */
  listCompatDevices(): Promise<DeviceId[]>;
  setCompatStatic(device: DeviceId, enabled: boolean): Promise<void>;
  /** Effect of every saved scene that has one. */
  listSceneEffects(): Promise<Array<[string, EffectRef]>>;
  /** First-run setup. */
  setupGet(): Promise<SetupState>;
  setupSet(state: SetupState): Promise<void>;
  setupEngineProbe(): Promise<EngineProbe>;
  /** Start the lighting engine; `elevated` restarts it with a UAC prompt (SMBus access). */
  setupStartEngine(elevated: boolean): Promise<EngineProbe>;
  /** Size every resizable zone that has 0 LEDs (max, capped at 120). */
  setupAutoSize(): Promise<AutoSizeReport>;
  /** Write the known state to these devices again. */
  setupReapply(devices: DeviceId[]): Promise<void>;
  /** PawnIO driver (RAM, motherboard and GPU lighting), read-only. */
  pawnioStatus(): Promise<PawnioStatus>;
  /** Install PawnIO with winget (one UAC prompt). Resolves with the new state. */
  pawnioInstall(): Promise<PawnioStatus>;
  /** Write the debug bundle (.zip) to `path`; resolves with the file written. */
  exportDiagnostics(path: string): Promise<string>;
  /** Running app version. */
  appVersion(): Promise<string>;
  /** Ask the release feed for a newer version. */
  checkUpdate(): Promise<UpdateInfo | null>;
  /** Download and install the update found by `checkUpdate`, then restart the app. */
  installUpdate(onProgress: (p: UpdateProgress) => void): Promise<void>;
}

export const EVENTS = {
  devicesChanged: 'devices://changed',
  backendStatus: 'backend://status',
  deviceAvailability: 'device://availability',
  stateChanged: 'state://changed',
  profileApplied: 'profile://applied',
  conflictsChanged: 'conflicts://changed',
  effectChanged: 'effect://changed',
  setupNotice: 'setup://notice'
} as const;

export interface EventHandlers {
  onDevicesChanged(cb: (devices: Device[]) => void): Promise<UnlistenFn>;
  onBackendStatus(cb: (e: BackendStatusEvent) => void): Promise<UnlistenFn>;
  onDeviceAvailability(cb: (e: AvailabilityEvent) => void): Promise<UnlistenFn>;
  onStateChanged(cb: (e: StateChangedEvent) => void): Promise<UnlistenFn>;
  onProfileApplied(cb: (e: ProfileAppliedEvent) => void): Promise<UnlistenFn>;
  /** Payload is the unfiltered conflict list (dismissed/ignored included). */
  onConflictsChanged(cb: (conflicts: Conflict[]) => void): Promise<UnlistenFn>;
  /** The running software effect changed (`null`: none running). */
  onEffectChanged(cb: (effect: EffectRef | null) => void): Promise<UnlistenFn>;
  /** Short text from background automation (auto-size, auto-close). */
  onSetupNotice(cb: (text: string) => void): Promise<UnlistenFn>;
}

const on = <T>(name: string, cb: (payload: T) => void): Promise<UnlistenFn> =>
  listen<T>(name, (e) => cb(e.payload));

export const events: EventHandlers = {
  onDevicesChanged: (cb) => on<Device[]>(EVENTS.devicesChanged, cb),
  onBackendStatus: (cb) => on<BackendStatusEvent>(EVENTS.backendStatus, cb),
  onDeviceAvailability: (cb) => on<AvailabilityEvent>(EVENTS.deviceAvailability, cb),
  onStateChanged: (cb) => on<StateChangedEvent>(EVENTS.stateChanged, cb),
  onProfileApplied: (cb) => on<ProfileAppliedEvent>(EVENTS.profileApplied, cb),
  onConflictsChanged: (cb) => on<Conflict[]>(EVENTS.conflictsChanged, cb),
  onEffectChanged: (cb) => on<EffectRef | null>(EVENTS.effectChanged, cb),
  onSetupNotice: (cb) => on<string>(EVENTS.setupNotice, cb)
};

let pendingUpdate: import('@tauri-apps/plugin-updater').Update | null = null;

export const api: Api = {
  listDevices: () => invoke('list_devices'),
  rescan: () => invoke('rescan'),
  backendStatus: () => invoke('backend_status'),
  setColor: (target, color) => invoke('set_color', { target, color }),
  setLedColors: (device, zone, colors) => invoke('set_led_colors', { device, zone, colors }),
  setBrightness: (target, value) => invoke('set_brightness', { target, value }),
  setMode: (device, mode, params) => invoke('set_mode', { device, mode, params }),
  resizeZone: (device, zone, size) => invoke('resize_zone', { device, zone, size }),
  getState: () => invoke('get_state'),
  listProfiles: () => invoke('list_profiles'),
  loadProfile: (name) => invoke('load_profile', { name }),
  saveProfile: (name) => invoke('save_profile', { name }),
  applyProfile: (name) => invoke('apply_profile', { name }),
  deleteProfile: (name) => invoke('delete_profile', { name }),
  renameProfile: (from, to) => invoke('rename_profile', { from, to }),
  importProfile: (path) => invoke('import_profile', { path }),
  exportProfile: (name, path) => invoke('export_profile', { name, path }),
  getSettings: () => invoke('get_settings'),
  setSettings: (settings) => invoke('set_settings', { settings }),
  openrgbLocate: () => invoke('openrgb_locate'),
  openrgbLaunch: () => invoke('openrgb_launch'),
  listEffects: () => invoke('list_effects'),
  listConflicts: () => invoke('list_conflicts'),
  rescanConflicts: () => invoke('rescan_conflicts'),
  getConflictSettings: () => invoke('get_conflict_settings'),
  setConflictSettings: (settings) => invoke('set_conflict_settings', { settings }),
  dismissConflict: (appId) => invoke('dismiss_conflict', { appId }),
  listExcluded: () => invoke('list_excluded'),
  previewCloseConflictingApp: (appId) => invoke('preview_close_conflicting_app', { appId }),
  closeConflictingApp: (appId, includeServices) => invoke('close_conflicting_app', { appId, includeServices }),
  closeConflictingAppElevated: (appId) => invoke('close_conflicting_app_elevated', { appId }),
  listAudioOutputs: () => invoke('list_audio_outputs'),
  getAudioSource: () => invoke('get_audio_source'),
  setAudioSource: (value) => invoke('set_audio_source', { value }),
  audioMeter: (on) => invoke('audio_meter', { on }),
  audioLevels: () => invoke('audio_levels'),
  effectCatalog: () => invoke('effect_catalog'),
  startEffect: (id, params) => invoke('start_effect', { id, params }),
  stopEffect: () => invoke('stop_effect'),
  getEffect: () => invoke('get_effect'),
  listBuiltinScenes: () => invoke('list_builtin_scenes'),
  getFavorites: () => invoke('get_favorites'),
  setFavorite: (key, on) => invoke('set_favorite', { key, on }),
  applyBuiltinScene: (name) => invoke('apply_builtin_scene', { name }),
  duplicateBuiltinScene: (name, newName = null, params = null) => invoke('duplicate_builtin_scene', { name, newName, params }),
  updateEffectParams: (params) => invoke('update_effect_params', { params }),
  listCompatDevices: () => invoke('list_compat_devices'),
  setCompatStatic: (device, enabled) => invoke('set_compat_static', { device, enabled }),
  listSceneEffects: () => invoke('list_scene_effects'),
  setupGet: () => invoke('setup_get'),
  setupSet: (state) => invoke('setup_set', { state }),
  setupEngineProbe: () => invoke('setup_engine_probe'),
  setupStartEngine: (elevated) => invoke('setup_start_engine', { elevated }),
  setupAutoSize: () => invoke('setup_auto_size'),
  setupReapply: (devices) => invoke('setup_reapply', { devices }),
  pawnioStatus: () => invoke('pawnio_status'),
  pawnioInstall: () => invoke('pawnio_install'),
  exportDiagnostics: (path) => invoke('export_diagnostics', { path }),
  appVersion: async () => (await import('@tauri-apps/api/app')).getVersion(),
  checkUpdate: async () => {
    const { check } = await import('@tauri-apps/plugin-updater');
    pendingUpdate = await check();
    return pendingUpdate
      ? { version: pendingUpdate.version, notes: pendingUpdate.body ?? null, date: pendingUpdate.date ?? null }
      : null;
  },
  installUpdate: async (onProgress) => {
    if (!pendingUpdate) throw new Error('No update to install. Check for updates first.');
    let done = 0;
    let total: number | null = null;
    await pendingUpdate.downloadAndInstall((e) => {
      if (e.event === 'Started') total = e.data.contentLength ?? null;
      else if (e.event === 'Progress') done += e.data.chunkLength;
      else return;
      onProgress({ done, total });
    });
    const { relaunch } = await import('@tauri-apps/plugin-process');
    await relaunch();
  }
};

// Re-exported for convenience.
export type { ColorSpec };
