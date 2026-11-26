import { describe, expect, it } from 'vitest';
import { createMock } from './api.mock';
import type { Conflict } from './conflicts.gen';
import {
  back,
  canGoto,
  closeSelection,
  complete,
  defaultKeep,
  fixNext,
  frontier,
  goto,
  initialFlow,
  isFinished,
  STEPS,
  withAlwaysClose
} from './setup';
import { SetupStore } from './stores/setup.svelte';
import type { Deps } from './stores/deps';

const conflict = (id: string, closable = true, warnings: string[] = []): Conflict => ({
  app_id: id,
  name: id,
  running_processes: [`${id}.exe`],
  running_services: [],
  affected_devices: [],
  severity: 'Block',
  fix: { kind: 'CloseApp', text: 'close it' },
  closable,
  warnings,
  bios_reinstall: null,
  reinstall_likely: false,
  windows_auto_install_hint: null
});

describe('wizard flow', () => {
  it('walks the five steps in order and cannot skip ahead', () => {
    let f = initialFlow();
    expect(STEPS).toHaveLength(5);
    expect(f.current).toBe(0);
    expect(canGoto(f, 1)).toBe(false);
    expect(goto(f, 3)).toEqual(f);
    for (let i = 0; i < 5; i++) {
      expect(f.current).toBe(i);
      f = complete(f, i);
    }
    expect(f.current).toBe(4);
    expect(isFinished(f)).toBe(true);
  });

  it('allows revisiting finished steps and going back', () => {
    let f = complete(complete(initialFlow(), 0), 1);
    expect(f.current).toBe(2);
    expect(frontier(f)).toBe(2);
    expect(canGoto(f, 0)).toBe(true);
    expect(canGoto(f, 3)).toBe(false);
    f = goto(f, 0);
    expect(f.current).toBe(0);
    // Completing an earlier step does not drag the user forward.
    f = complete(f, 0);
    expect(f.current).toBe(1);
    expect(back(initialFlow()).current).toBe(0);
    expect(back(f).current).toBe(0);
  });

  it('completing a step that is not on screen keeps the screen', () => {
    const f = { ...initialFlow(), current: 2 };
    expect(complete(f, 0).current).toBe(2);
  });
});

describe('app closing choices', () => {
  it('keeps warned and unclosable apps by default', () => {
    expect(defaultKeep(conflict('a'))).toBe(false);
    expect(defaultKeep(conflict('sonar', true, ['audio stops']))).toBe(true);
    expect(defaultKeep(conflict('anticheat', false))).toBe(true);
  });

  it('closes only apps the user left on Close', () => {
    const list = [conflict('a'), conflict('sonar', true, ['audio']), conflict('ac', false), conflict('b')];
    expect(closeSelection(list, {})).toEqual(['a', 'b']);
    expect(closeSelection(list, { sonar: false })).toEqual(['a', 'sonar', 'b']);
    expect(closeSelection(list, { a: true })).toEqual(['b']);
    expect(closeSelection(list, { ac: false })).toEqual(['a', 'b']); // never closes unclosable apps
  });

  it('adds closed apps to the always list; warned ones only when closed on purpose', () => {
    const base = { completed: false, smbus_elevated: false, always_close: ['x'], allow_warned: [] };
    const list = [conflict('a'), conflict('sonar', true, ['audio'])];
    expect(withAlwaysClose(base, list, ['a'], false)).toBe(base);
    const s = withAlwaysClose(base, list, ['a', 'sonar', 'x'], true);
    expect(s.always_close).toEqual(['x', 'a', 'sonar']);
    expect(s.allow_warned).toEqual(['sonar']);
  });
});

describe('guided fix', () => {
  it('cycles channels until something is lit', () => {
    expect(fixNext(0, 3, 'dark')).toEqual({ phase: 'fix', index: 1 });
    expect(fixNext(1, 3, 'dark')).toEqual({ phase: 'fix', index: 2 });
    expect(fixNext(2, 3, 'dark')).toEqual({ phase: 'none', index: 2 });
    expect(fixNext(1, 3, 'lit')).toEqual({ phase: 'found', index: 1 });
  });
});

function deps(opts: { missing?: boolean } = {}): Deps {
  const m = createMock({ missingOpenRgb: opts.missing ?? false });
  return { api: m.api, events: m.events };
}

describe('SetupStore', () => {
  it('shows the wizard until setup completes, then saves completion', async () => {
    const d = deps();
    await d.api.setupSet({ completed: false, smbus_elevated: false, always_close: [], allow_warned: [] });
    const s = new SetupStore();
    await s.init(d);
    expect(s.visible).toBe(true);
    expect(await d.api.setupGet()).toMatchObject({ completed: false });
    expect(await s.finish()).toBe(true);
    expect(s.visible).toBe(false);
    expect((await d.api.setupGet()).completed).toBe(true);
  });

  it('starts hidden for finished setups and can be re-run', async () => {
    const s = new SetupStore();
    await s.init(deps());
    expect(s.visible).toBe(false);
    s.restart();
    expect(s.visible).toBe(true);
    expect(s.step).toBe(0);
  });

  it('starts the engine, then lets step 1 continue', async () => {
    const d = deps();
    const s = new SetupStore();
    await s.init(d);
    await s.runEngine();
    expect(s.engineReady).toBe(true);
    await s.next();
    expect(s.step).toBe(1);
    expect(s.flow.done[0]).toBe(true);
  });

  it('offers install when OpenRGB is missing and blocks continue', async () => {
    const s = new SetupStore();
    await s.init(deps({ missing: true }));
    await s.runEngine();
    expect(s.probe?.source).toBe('Missing');
    expect(s.engineReady).toBe(false);
  });

  it('remembers the elevated choice', async () => {
    const d = deps();
    const s = new SetupStore();
    await s.init(d);
    await s.allowElevated();
    expect(s.saved.smbus_elevated).toBe(true);
  });
});
