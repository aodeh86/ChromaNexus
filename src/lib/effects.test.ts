import { describe, expect, it } from 'vitest';
import { createMock } from './api.mock';
import {
  BUILTIN_SCENES,
  EFFECT_CATALOG,
  defaultParams,
  hardwareCapable,
  paramsFromRef,
  renderEffect,
  resolveColors,
  sameEffect,
  sanitizeParams,
  speedMul,
  targetLabel,
  toggleTarget,
  toHsv
} from './effects';
import { createClock, STILL_TIME, type ClockEnv } from './preview-clock';
import { EffectsStore } from './stores/effects.svelte';
import type { Deps } from './stores/deps';
import type { Device } from './types.gen';

const info = (id: string) => EFFECT_CATALOG.find((e) => e.id === id)!;

describe('catalog and params', () => {
  it('has every effect, unique ids, with matching slots', () => {
    const ids = EFFECT_CATALOG.map((e) => e.id);
    expect(ids.slice(0, 9)).toEqual(['neon', 'neon_pulse', 'breathing', 'color_cycle', 'rainbow_wave', 'comet', 'fire', 'aurora', 'static_gradient']);
    expect(ids.length).toBe(28);
    expect(new Set(ids).size).toBe(ids.length);
    for (const e of EFFECT_CATALOG) expect(e.default_colors.length).toBe(e.color_labels.length);
  });

  it('defaults are independent copies', () => {
    const a = defaultParams(info('neon_pulse'));
    a.colors[0].r = 1;
    expect(info('neon_pulse').default_colors[0].r).toBe(255);
    expect(a).toMatchObject({ speed: 50, brightness: 100, targets: null, fps: 30, hardware: false });
  });

  it('sanitize clamps and snaps the frame rate', () => {
    const p = sanitizeParams({ ...defaultParams(info('neon')), speed: 180, brightness: -5, fps: 60 });
    expect([p.speed, p.brightness, p.fps]).toEqual([100, 0, 30]);
    expect(sanitizeParams({ ...p, fps: 10 }).fps).toBe(15);
  });

  it('reads stored params with missing fields', () => {
    const p = paramsFromRef(info('comet'), { speed: 70, colors: [{ r: 1, g: 2, b: 3 }] });
    expect(p.speed).toBe(70);
    expect(p.colors[0]).toEqual({ r: 1, g: 2, b: 3 });
    expect(p.colors[1]).toEqual(info('comet').default_colors[1]);
    expect(p.brightness).toBe(100);
    expect(paramsFromRef(info('comet'), null)).toEqual(defaultParams(info('comet')));
  });

  it('resolves colors slot by slot', () => {
    expect(resolveColors(info('aurora'), [{ r: 9, g: 9, b: 9 }])).toEqual([{ r: 9, g: 9, b: 9 }, ...info('aurora').default_colors.slice(1)]);
  });

  it('compares effects ignoring key order', () => {
    const a = { id: 'x', params: { speed: 1, colors: [{ r: 1, g: 2, b: 3 }] } };
    const b = { id: 'x', params: { colors: [{ b: 3, g: 2, r: 1 }], speed: 1 } };
    expect(sameEffect(a, b)).toBe(true);
    expect(sameEffect(a, { ...b, id: 'y' })).toBe(false);
    expect(sameEffect(a, null)).toBe(false);
    expect(sameEffect(null, null)).toBe(true);
  });

  it('built-in scenes are valid', () => {
    expect(BUILTIN_SCENES.length).toBeGreaterThanOrEqual(10);
    const names = new Set(BUILTIN_SCENES.map((s) => s.name.toLowerCase()));
    expect(names.size).toBe(BUILTIN_SCENES.length);
    for (const s of BUILTIN_SCENES) {
      const i = info(s.effect.id);
      expect(i, s.name).toBeDefined();
      const p = s.effect.params as { colors: unknown[]; speed: number; brightness: number; targets: unknown };
      expect(p.colors.length).toBeLessThanOrEqual(i.color_labels.length);
      expect(p.speed).toBeLessThanOrEqual(100);
      expect(p.targets).toBeNull();
    }
  });
});

describe('targets and hardware', () => {
  it('toggles devices', () => {
    expect(toggleTarget(['a'], 'b')).toEqual(['a', 'b']);
    expect(toggleTarget(['a', 'b'], 'a')).toEqual(['b']);
  });

  it('labels the scope', () => {
    expect(targetLabel(null, 6)).toBe('All devices');
    expect(targetLabel([], 6)).toBe('No devices');
    expect(targetLabel(['a'], 6)).toBe('1 device');
    expect(targetLabel(['a', 'b'], 6)).toBe('2 devices');
    expect(targetLabel(['a', 'b'], 2)).toBe('All devices');
  });

  it('finds devices with a matching hardware mode', async () => {
    const m = createMock({ missingOpenRgb: false });
    const devices = await m.api.listDevices();
    // The mock devices have Static, Breathe, Wave and Off: "Breathe" matches breathing effects.
    const cap = hardwareCapable(info('breathing'), devices, null);
    expect(cap.length).toBe(5);
    expect(hardwareCapable(info('aurora'), devices, null)).toEqual([]);
    expect(hardwareCapable(info('breathing'), devices, [devices[0].id]).length).toBe(1);
    const gone: Device[] = devices.map((d) => ({ ...d, available: false }));
    expect(hardwareCapable(info('breathing'), gone, null)).toEqual([]);
  });
});

describe('preview renderer', () => {
  const ids = EFFECT_CATALOG.map((e) => e.id);

  it('is deterministic and fills every LED', () => {
    for (const id of ids) {
      const colors = resolveColors(info(id), []);
      for (const t of [0, 1.7, 33.3]) {
        const a = renderEffect(id, colors, t, 24);
        expect(a).toEqual(renderEffect(id, colors, t, 24));
        expect(a.length).toBe(24);
        for (const c of a) for (const v of [c.r, c.g, c.b]) expect(v >= 0 && v <= 255 && Number.isInteger(v)).toBe(true);
      }
    }
  });

  it('animates, except the static gradient', () => {
    for (const id of ids) {
      const colors = resolveColors(info(id), []);
      const a = renderEffect(id, colors, 0, 24);
      const later = [1.5, 2.2, 3.7, 5.1].map((t) => renderEffect(id, colors, t, 24));
      if (id === 'static_gradient') expect(later.every((b) => JSON.stringify(b) === JSON.stringify(a))).toBe(true);
      else expect(later.some((b) => JSON.stringify(b) !== JSON.stringify(a)), id).toBe(true);
    }
  });

  it('rainbow hue rises along the strip, fire stays warm, gradient hits its ends', () => {
    const rb = renderEffect('rainbow_wave', [], 0, 30);
    expect(toHsv(rb[1])[0]).toBeGreaterThan(toHsv(rb[0])[0]);
    for (const c of renderEffect('fire', resolveColors(info('fire'), []), 3, 30)) {
      expect(c.r).toBeGreaterThanOrEqual(c.g);
      expect(c.g).toBeGreaterThanOrEqual(c.b);
    }
    const g = renderEffect('static_gradient', resolveColors(info('static_gradient'), []), 0, 10);
    expect(g[0]).toEqual(info('static_gradient').default_colors[0]);
    expect(g[9]).toEqual(info('static_gradient').default_colors[1]);
  });

  it('speed maps 0 / 50 / 100 to x0.25 / x1 / x4', () => {
    expect(speedMul(0)).toBeCloseTo(0.25);
    expect(speedMul(50)).toBeCloseTo(1);
    expect(speedMul(100)).toBeCloseTo(4);
  });
});

function fakeEnv() {
  const cbs: Array<(now: number) => void> = [];
  const listeners = new Set<() => void>();
  const s = { hidden: false, reduced: false, now: 0, cancelled: 0 };
  const env: ClockEnv = {
    raf: (cb) => cbs.push(cb),
    cancel: () => {
      s.cancelled++;
      cbs.length = 0;
    },
    now: () => s.now,
    hidden: () => s.hidden,
    reducedMotion: () => s.reduced,
    onChange: (cb) => {
      listeners.add(cb);
      return () => listeners.delete(cb);
    }
  };
  const step = (ms: number) => {
    s.now += ms;
    const run = cbs.splice(0);
    run.forEach((cb) => cb(s.now));
  };
  const change = () => [...listeners].forEach((l) => l());
  return { env, s, step, change, pending: () => cbs.length, listeners };
}

describe('preview clock', () => {
  it('runs only while someone listens and the window is visible', () => {
    const f = fakeEnv();
    const clock = createClock(f.env);
    expect(f.pending()).toBe(0);
    const seen: number[] = [];
    const off = clock.subscribe((t) => seen.push(t));
    expect(clock.running).toBe(true);
    f.step(60);
    f.step(60);
    expect(seen.length).toBeGreaterThanOrEqual(3);
    // Window hidden: the loop stops by itself.
    f.s.hidden = true;
    f.change();
    expect(clock.running).toBe(false);
    expect(f.pending()).toBe(0);
    f.s.hidden = false;
    f.change();
    expect(clock.running).toBe(true);
    off();
    expect(clock.running).toBe(false);
    expect(f.listeners.size).toBe(0);
  });

  it('throttles to about 20 frames a second', () => {
    const f = fakeEnv();
    const clock = createClock(f.env);
    let n = 0;
    clock.subscribe(() => n++);
    n = 0;
    for (let i = 0; i < 60; i++) f.step(16.7);
    expect(n).toBeGreaterThan(15);
    expect(n).toBeLessThan(25);
  });

  it('shows one still frame and never loops under reduced motion', () => {
    const f = fakeEnv();
    f.s.reduced = true;
    const clock = createClock(f.env);
    const seen: number[] = [];
    clock.subscribe((t) => seen.push(t));
    expect(seen.every((t) => t === STILL_TIME)).toBe(true);
    expect(clock.running).toBe(false);
    expect(f.pending()).toBe(0);
  });
});

describe('EffectsStore', () => {
  function deps(): Deps & { errors: unknown[] } {
    const errors: unknown[] = [];
    const m = createMock({ missingOpenRgb: false });
    return { api: m.api, events: m.events, onError: (e) => errors.push(e), errors };
  }

  it('loads, starts, follows events and stops', async () => {
    const d = deps();
    const s = new EffectsStore();
    await s.init(d);
    expect(s.catalog.length).toBe(EFFECT_CATALOG.length);
    expect(s.builtin.length).toBeGreaterThanOrEqual(10);
    expect(s.active).toBeNull();
    const n = await s.start('neon_pulse', defaultParams(info('neon_pulse')));
    expect(n).toBe(6);
    expect(s.active?.id).toBe('neon_pulse');
    expect(await d.api.getEffect()).toMatchObject({ id: 'neon_pulse' });
    expect(await s.stop()).toBe(true);
    expect(s.active).toBeNull();
    expect(d.errors).toEqual([]);
  });

  it('reports unknown effects through onError', async () => {
    const d = deps();
    const s = new EffectsStore();
    await s.init(d);
    expect(await s.start('nope', defaultParams(info('neon')))).toBeNull();
    expect(d.errors.length).toBe(1);
  });

  it('applies a built-in scene and duplicates it into saved scenes', async () => {
    const d = deps();
    const s = new EffectsStore();
    await s.init(d);
    expect(await s.applyBuiltin('Inferno')).toBe(true);
    expect(s.active?.id).toBe('fire');
    expect(s.isLive(s.builtin.find((b) => b.name === 'Inferno')!.effect)).toBe(true);
    expect(await s.duplicate('Inferno')).toBe('Inferno');
    expect(await s.duplicate('Inferno')).toBe('Inferno (2)');
    expect(s.sceneEffects['Inferno']?.id).toBe('fire');
    const saved = await d.api.loadProfile('Inferno');
    expect(saved.devices).toEqual([]);
    expect(saved.effect?.id).toBe('fire');
  });

  it('All off clears the effect in the mock like the real engine', async () => {
    const d = deps();
    const s = new EffectsStore();
    await s.init(d);
    await s.start('breathing', defaultParams(info('breathing')));
    await d.api.setBrightness('All', 0);
    expect(s.active).toBeNull();
  });
});
