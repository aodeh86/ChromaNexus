// Conflict filtering and exclusion labels used by the UI. Author: Adel Odeh (AO).
import type { BiosHint, CloseReport, Conflict, ConflictSettings } from './conflicts.gen';
import type { DeviceId } from './types.gen';

export type ConflictState = 'visible' | 'dismissed' | 'ignored';

export function ruleModeFor(settings: ConflictSettings, appId: string): 'YieldDevices' | 'Ignore' | null {
  for (const r of settings.rules) {
    if (typeof r === 'object' && 'App' in r && r.App.app_id === appId) return r.App.mode;
  }
  return null;
}

export function conflictState(c: Conflict, settings: ConflictSettings): ConflictState {
  if (ruleModeFor(settings, c.app_id) === 'Ignore') return 'ignored';
  if (settings.dismissed.includes(c.app_id)) return 'dismissed';
  return 'visible';
}

/** The event payload is unfiltered. Hide dismissed apps and apps set to Ignore. */
export function visibleConflicts(list: Conflict[], settings: ConflictSettings): Conflict[] {
  return list.filter((c) => conflictState(c, settings) === 'visible');
}

/** True when the app's devices are already yielded, by rule or by auto-yield. */
export function isYielded(c: Conflict, settings: ConflictSettings): boolean {
  if (ruleModeFor(settings, c.app_id) === 'YieldDevices') return true;
  return settings.auto_yield && c.severity === 'Block';
}

/** Name shown in the "Paused" badge for an excluded device, or null when none applies. */
export function pausedBy(id: DeviceId, list: Conflict[], settings: ConflictSettings): string | null {
  const hits = list.filter((c) => c.affected_devices.includes(id) && conflictState(c, settings) !== 'ignored');
  const yielded = hits.find((c) => isYielded(c, settings)) ?? hits[0];
  return yielded?.name ?? null;
}

/** Human text for an exclusion rule. */
export function ruleLabel(r: ConflictSettings['rules'][number], deviceName: (id: DeviceId) => string): string {
  if (typeof r !== 'object') return String(r);
  if ('Device' in r) return `Device: ${deviceName(r.Device)}`;
  if ('Vendor' in r) return `Vendor ID 0x${r.Vendor.vid.toString(16).toUpperCase().padStart(4, '0')}`;
  if ('DeviceType' in r) return `All ${r.DeviceType} devices`;
  return `${r.App.mode === 'Ignore' ? 'Ignore' : 'Yield devices to'} app ${r.App.app_id}`;
}

/** "SteelSeries GG / Engine" -> "SteelSeries GG". */
export function shortAppName(name: string): string {
  return name.split(' / ')[0].trim();
}

/** Process count in a report: entries look like `name.exe` or `name.exe x8`. */
export function killedCount(names: string[]): number {
  return names.reduce((n, s) => n + Number(/ x(\d+)$/.exec(s)?.[1] ?? 1), 0);
}

/** One-line result for a toast. */
export function closeSummary(r: CloseReport): string {
  const parts: string[] = [];
  const k = killedCount(r.killed);
  if (k) parts.push(`closed ${k} ${k === 1 ? 'process' : 'processes'}`);
  if (r.stopped_services.length) {
    const n = r.stopped_services.length;
    parts.push(`stopped ${n} ${n === 1 ? 'service' : 'services'}`);
  }
  if (r.failed.length) parts.push(`${r.failed.length} could not be closed`);
  if (!parts.length) return 'Nothing was running to close.';
  const text = parts.join(', ');
  return text.charAt(0).toUpperCase() + text.slice(1) + '.';
}

/** Step list for turning off a BIOS "reinstall vendor app" option. */
export function biosSteps(h: BiosHint): string[] {
  return [
    'Restart the PC and press Del (or F2) repeatedly while the logo shows.',
    `Open ${h.path_hint}.`,
    `Set "${h.setting}" to Disabled.`,
    'Press F10, then confirm to save and exit.',
  ];
}
