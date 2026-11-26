import { describe, expect, it } from 'vitest';
import type { Conflict, ConflictSettings } from './conflicts.gen';
import { biosSteps, closeSummary, conflictState, isYielded, killedCount, pausedBy, shortAppName, visibleConflicts } from './conflicts';

const mk = (id: string, devs: string[] = [], severity: 'Block' | 'Warn' = 'Block'): Conflict => ({
  app_id: id,
  name: id.toUpperCase(),
  running_processes: [],
  running_services: [],
  affected_devices: devs,
  severity,
  fix: { kind: 'CloseApp', text: 'Close it' },
  closable: true,
  warnings: [],
  bios_reinstall: null,
  reinstall_likely: false,
  windows_auto_install_hint: null
});
const base: ConflictSettings = { rules: [], auto_yield: true, dismissed: [] };

describe('conflict filtering', () => {
  const list = [mk('a', ['d1']), mk('b', ['d2']), mk('c', [], 'Warn')];

  it('shows everything by default', () => {
    expect(visibleConflicts(list, base)).toHaveLength(3);
  });
  it('drops dismissed and ignored apps', () => {
    const s: ConflictSettings = { ...base, dismissed: ['a'], rules: [{ App: { app_id: 'b', mode: 'Ignore' } }] };
    expect(visibleConflicts(list, s).map((c) => c.app_id)).toEqual(['c']);
    expect(conflictState(list[0], s)).toBe('dismissed');
    expect(conflictState(list[1], s)).toBe('ignored');
  });
  it('keeps yield rules visible', () => {
    const s: ConflictSettings = { ...base, rules: [{ App: { app_id: 'c', mode: 'YieldDevices' } }] };
    expect(visibleConflicts(list, s)).toHaveLength(3);
    expect(isYielded(list[2], s)).toBe(true);
  });
  it('auto-yield only covers Block severity', () => {
    expect(isYielded(list[0], base)).toBe(true);
    expect(isYielded(list[2], base)).toBe(false);
    expect(isYielded(list[0], { ...base, auto_yield: false })).toBe(false);
  });
  it('names the app pausing a device', () => {
    expect(pausedBy('d1', list, base)).toBe('A');
    expect(pausedBy('d9', list, base)).toBeNull();
    const ign: ConflictSettings = { ...base, rules: [{ App: { app_id: 'a', mode: 'Ignore' } }] };
    expect(pausedBy('d1', list, ign)).toBeNull();
  });
});

describe('close report text', () => {
  it('counts collapsed process names', () => {
    expect(killedCount(['a.exe', 'b.exe x8'])).toBe(9);
    expect(killedCount([])).toBe(0);
  });
  it('summarises a report', () => {
    expect(closeSummary({ killed: ['a.exe', 'b.exe x8'], stopped_services: ['svc'], failed: [], needs_admin: false })).toBe(
      'Closed 9 processes, stopped 1 service.'
    );
    expect(closeSummary({ killed: [], stopped_services: [], failed: [['svc', 'access denied']], needs_admin: true })).toBe(
      '1 could not be closed.'
    );
    expect(closeSummary({ killed: [], stopped_services: [], failed: [], needs_admin: false })).toBe('Nothing was running to close.');
  });
  it('shortens vendor names', () => {
    expect(shortAppName('SteelSeries GG / Engine')).toBe('SteelSeries GG');
    expect(shortAppName('Corsair iCUE')).toBe('Corsair iCUE');
  });
});

describe('bios reinstall steps', () => {
  it('names the setting and path and ends with save', () => {
    const s = biosSteps({ vendor: 'MSI', setting: 'MSI Driver Utility Installer', path_hint: 'Settings > Advanced' });
    expect(s).toHaveLength(4);
    expect(s[1]).toContain('Settings > Advanced');
    expect(s[2]).toContain('MSI Driver Utility Installer');
    expect(s[3]).toContain('F10');
  });
});
