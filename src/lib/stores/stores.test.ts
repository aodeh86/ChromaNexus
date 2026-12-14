import { describe, expect, it, vi } from 'vitest';
import { createMock } from '../api.mock';
import { ledStrip, sceneLines } from '../leds';
import type { Deps } from './deps';
import { ConflictsStore } from './conflicts.svelte';
import { DevicesStore } from './devices.svelte';
import { ProfilesStore } from './profiles.svelte';
import { SettingsStore } from './settings.svelte';
import { StatusStore, statusKind, statusText } from './status.svelte';

function deps(opts: { missingOpenRgb?: boolean } = {}): Deps & { errors: unknown[] } {
  const errors: unknown[] = [];
  const m = createMock({ missingOpenRgb: opts.missingOpenRgb ?? false });
  return { api: m.api, events: m.events, onError: (e) => errors.push(e), errors };
}

const tick = () => new Promise((r) => setTimeout(r, 60));

describe('DevicesStore', () => {
  it('loads devices and state, selects the first', async () => {
    const d = deps();
    const s = new DevicesStore();
    await s.init(d);
    expect(s.count).toBe(6);
    expect(s.selectedId).toBe(s.devices[0].id);
    expect(s.ledTotal).toBe(s.devices.reduce((n, x) => n + x.led_count, 0));
    expect(s.stateOf(s.devices[0].id)?.brightness).toBe(78);
  });

  it('optimistically updates color and writes through the coalescer', async () => {
    const d = deps();
    const spy = vi.spyOn(d.api, 'setColor');
    const s = new DevicesStore();
    await s.init(d);
    const id = s.devices[0].id;
    for (let i = 0; i < 20; i++) s.setColor(id, { r: i, g: 0, b: 255 });
    expect(s.colorOf(id)).toEqual({ r: 19, g: 0, b: 255 });
    s.commitColor(id);
    expect(spy).toHaveBeenCalledTimes(1);
    expect(spy).toHaveBeenCalledWith({ Device: id }, { r: 19, g: 0, b: 255 });
  });

  it('targets a single zone', async () => {
    const d = deps();
    const spy = vi.spyOn(d.api, 'setColor');
    const s = new DevicesStore();
    await s.init(d);
    const dev = s.devices[0];
    s.setColor(dev.id, { r: 255, g: 0, b: 0 }, 1);
    s.commitColor(dev.id, 1);
    expect(spy).toHaveBeenCalledWith({ Zone: [dev.id, 1] }, { r: 255, g: 0, b: 0 });
    expect(s.colorOf(dev.id, 1)).toEqual({ r: 255, g: 0, b: 0 });
    expect(s.colorOf(dev.id, 0)).not.toEqual({ r: 255, g: 0, b: 0 });
  });

  it('toggles off and restores brightness', async () => {
    const d = deps();
    const s = new DevicesStore();
    await s.init(d);
    const dev = s.devices[0];
    expect(s.isOn(dev)).toBe(true);
    s.toggle(dev.id);
    expect(s.isOn(dev)).toBe(false);
    expect(s.stateOf(dev.id)?.brightness).toBe(0);
    s.toggle(dev.id);
    expect(s.isOn(dev)).toBe(true);
    expect(s.stateOf(dev.id)?.brightness).toBe(78);
  });

  it('applies backend state events and device list changes', async () => {
    const d = deps();
    const s = new DevicesStore();
    await s.init(d);
    const first = s.devices[0].id;
    await d.api.setBrightness({ Device: first }, 12);
    await tick();
    expect(s.stateOf(first)?.brightness).toBe(12);
    s.select(s.devices[3].id);
    s.setDevices(s.devices.slice(0, 2));
    expect(s.selectedId).toBe(first);
    s.setDevices([]);
    expect(s.selectedId).toBeNull();
  });

  it('applyTo sets color + brightness on selected devices only', async () => {
    const d = deps();
    const s = new DevicesStore();
    await s.init(d);
    const [a, b] = s.devices;
    const ok = await s.applyTo([a.id], { r: 1, g: 2, b: 3 }, 40);
    expect(ok).toBe(true);
    expect(s.colorOf(a.id)).toEqual({ r: 1, g: 2, b: 3 });
    expect(s.stateOf(a.id)?.brightness).toBe(40);
    expect(s.colorOf(b.id)).not.toEqual({ r: 1, g: 2, b: 3 });
  });

  it('switching mode updates the active mode', async () => {
    const d = deps();
    const s = new DevicesStore();
    await s.init(d);
    const dev = s.devices[0];
    s.setMode(dev.id, 2);
    expect(s.activeMode(dev)).toBe(2);
  });
});

describe('led strip', () => {
  it('reflects per-led colors and samples long devices', async () => {
    const d = deps();
    const s = new DevicesStore();
    await s.init(d);
    const kb = s.devices.find((x) => x.name.includes('BlackWidow'))!;
    const strip = s.strip(kb, 64)!;
    expect(strip).toHaveLength(64);
    const dev = s.devices[1];
    await d.api.setLedColors(dev.id, 0, [
      { r: 255, g: 0, b: 0 },
      { r: 0, g: 255, b: 0 }
    ]);
    await tick();
    const mb = ledStrip(dev, s.stateOf(dev.id), 64)!;
    expect(mb).toHaveLength(dev.led_count);
  });

  it('is black when the device is off and null without state', async () => {
    const d = deps();
    const s = new DevicesStore();
    await s.init(d);
    const dev = s.devices[0];
    expect(ledStrip(dev, undefined)).toBeNull();
    s.toggle(dev.id);
    expect(s.strip(dev)!.every((c) => c.r === 0 && c.g === 0 && c.b === 0)).toBe(true);
  });

  it('splits scene names for the hero', () => {
    expect(sceneLines('After Dark')).toEqual(['AFTER', 'DARK']);
    expect(sceneLines('Ember')).toEqual(['EMBER', null]);
    expect(sceneLines('builtin:Blood Moon')).toEqual(['BLOOD', 'MOON']);
  });
});

describe('ProfilesStore', () => {
  it('lists, saves, renames, applies and deletes', async () => {
    const d = deps();
    const p = new ProfilesStore();
    await p.init(d, 'After Dark');
    expect(p.list.map((x) => x.name)).toEqual(['After Dark', 'Daylight', 'Ember', 'Ocean']);
    expect(p.exists('daylight')).toBe(true);

    expect(await p.saveCurrent('  Movie  ')).toBe(true);
    expect(p.exists('Movie')).toBe(true);
    expect(p.active).toBe('Movie');

    expect(await p.rename('Movie', 'Cinema')).toBe(true);
    expect(p.exists('Movie')).toBe(false);
    expect(p.active).toBe('Cinema');

    expect(await p.apply('Ember')).toBe(true);
    expect(p.active).toBe('Ember');
    expect(p.lastReport?.report.applied).toBe(6);

    expect(await p.remove('Ember')).toBe(true);
    expect(p.active).toBeNull();
    expect(p.list).toHaveLength(4);
  });

  it('ignores empty names and reports errors', async () => {
    const d = deps();
    const p = new ProfilesStore();
    await p.init(d);
    expect(await p.saveCurrent('   ')).toBe(false);
    expect(await p.apply('Nope')).toBe(false);
    expect(d.errors).toHaveLength(1);
  });

  it('follows profile://applied events', async () => {
    const d = deps();
    const p = new ProfilesStore();
    await p.init(d);
    await d.api.applyProfile('Ocean');
    await tick();
    expect(p.active).toBe('Ocean');
  });
});

describe('SettingsStore', () => {
  it('updates optimistically and persists', async () => {
    const d = deps();
    const s = new SettingsStore();
    await s.init(d);
    await s.update({ start_minimized: true });
    expect(s.value?.start_minimized).toBe(true);
    expect((await d.api.getSettings()).start_minimized).toBe(true);
    await s.updateOpenRgb({ port: 7000 });
    expect((await d.api.getSettings()).openrgb.port).toBe(7000);
  });

  it('rolls back when the backend rejects', async () => {
    const d = deps();
    vi.spyOn(d.api, 'setSettings').mockRejectedValue({ code: 'io', message: 'nope' });
    const s = new SettingsStore();
    await s.init(d);
    await s.update({ autostart: false });
    expect(s.value?.autostart).toBe(true);
    expect(d.errors).toHaveLength(1);
  });

  it('reorders backend priority', async () => {
    const d = deps();
    const s = new SettingsStore();
    await s.init(d);
    await s.movePriority('dynlight', -1);
    expect(s.value?.prefer_backend).toEqual(['dynlight', 'openrgb']);
    await s.movePriority('dynlight', -1);
    expect(s.value?.prefer_backend).toEqual(['dynlight', 'openrgb']);
  });
});

describe('StatusStore', () => {
  it('tracks statuses and detects missing OpenRGB', async () => {
    const ok = new StatusStore();
    await ok.init(deps());
    expect(ok.needsOpenRgbSetup).toBe(false);
    expect(statusKind(ok.get('openrgb'))).toBe('connected');

    const missing = new StatusStore();
    await missing.init(deps({ missingOpenRgb: true }));
    expect(missing.needsOpenRgbSetup).toBe(true);
    expect(statusKind(missing.get('openrgb'))).toBe('unavailable');
  });

  it('formats status text', () => {
    expect(statusText('Connecting')).toBe('connecting');
    expect(statusText({ Connected: { detail: 'foreground' } })).toBe('foreground');
    expect(statusKind('Disabled')).toBe('disabled');
  });
});

describe('ConflictsStore', () => {
  it('filters dismissed and ignored, badges excluded devices', async () => {
    const m = createMock({ conflict: true });
    const s = new ConflictsStore();
    await s.init({ api: m.api, events: m.events });
    expect(s.visible.map((c) => c.app_id)).toEqual(['steelseries_gg']);
    expect(s.pausedLabel('dynlight:mouse')).toBe('SteelSeries GG');
    await s.dismiss('steelseries_gg');
    await tick();
    expect(s.visible).toHaveLength(0);
    expect(s.all).toHaveLength(1);
    await s.restore('steelseries_gg');
    await s.setAppMode('steelseries_gg', 'Ignore');
    await tick();
    expect(s.visible).toHaveLength(0);
    expect(s.pausedLabel('dynlight:mouse')).toBeNull();
  });
});

describe('ConflictsStore close app', () => {
  it('previews, closes and clears the conflict', async () => {
    const m = createMock({ conflict: true });
    const s = new ConflictsStore();
    await s.init({ api: m.api, events: m.events });
    const v = await s.preview('steelseries_gg');
    expect(v.processes).toContain('SteelSeriesGG.exe');
    expect(v.warnings[0]).toContain('Sonar');
    const r = await s.closeApp('steelseries_gg', true);
    expect(r.killed).toContain('SteelSeriesGG.exe');
    expect(r.stopped_services).toEqual(['SteelSeriesGGUpdateServiceProxy']);
    await tick();
    expect(s.all).toHaveLength(0);
  });

  it('refuses unknown apps and walks the admin path', async () => {
    const m = createMock({ conflict: true, closeNeedsAdmin: true });
    const s = new ConflictsStore();
    await s.init({ api: m.api, events: m.events });
    await expect(s.closeApp('../../evil', true)).rejects.toMatchObject({ code: 'unknown_app' });
    const r = await s.closeApp('steelseries_gg', true);
    expect(r.needs_admin).toBe(true);
    expect(r.failed[0][0]).toBe('SteelSeriesGGUpdateServiceProxy');
    await tick();
    expect(s.all).toHaveLength(1);
    const r2 = await s.closeAppElevated('steelseries_gg');
    expect(r2.stopped_services).toEqual(['SteelSeriesGGUpdateServiceProxy']);
    await tick();
    expect(s.all).toHaveLength(0);
  });
});

describe('zone resize', () => {
  it('resizes through the mock and updates the store', async () => {
    const d = deps();
    const s = new DevicesStore();
    await s.init(d);
    const mb = s.devices[0];
    const z = mb.zones.find((x) => x.resizable && x.leds.length === 0)!;
    const updated = await d.api.resizeZone(mb.id, z.id, 24);
    s.replaceDevice(updated);
    expect(s.devices[0].zones.find((x) => x.id === z.id)!.leds).toHaveLength(24);
  });
});

describe('EffectsStore live tuning', () => {
  const params = (speed: number) => ({ colors: [], speed, brightness: 100, targets: null, fps: 30, hardware: false });

  it('updates the running effect without restarting it, coalesced to 10/s', async () => {
    const { EffectsStore } = await import('./effects.svelte');
    const d = deps();
    const update = vi.spyOn(d.api, 'updateEffectParams');
    const start = vi.spyOn(d.api, 'startEffect');
    let t = 0;
    const s = new EffectsStore();
    s.tuneOptions = { intervalMs: 100, now: () => t, schedule: (cb) => setTimeout(cb, 0) };
    await s.init(d);
    await s.start('comet', params(50));
    expect(start).toHaveBeenCalledTimes(1);
    // A drag: 40 changes within one second of fake time.
    for (let i = 0; i < 40; i++) {
      t += 25;
      s.tune(params(51 + i));
      await new Promise((r) => setTimeout(r, 1));
    }
    s.flushTune();
    await tick();
    expect(start).toHaveBeenCalledTimes(1);
    expect(update.mock.calls.length).toBeGreaterThanOrEqual(2);
    expect(update.mock.calls.length).toBeLessThanOrEqual(11);
    const last = update.mock.calls.at(-1)![0];
    expect(last.speed).toBe(90);
    expect((s.active!.params as { speed: number }).speed).toBe(90);
    // Never two calls closer than 100 ms of fake time apart is enforced by the coalescer.
  });

  it('does nothing when no effect is running', async () => {
    const { EffectsStore } = await import('./effects.svelte');
    const d = deps();
    const update = vi.spyOn(d.api, 'updateEffectParams');
    const s = new EffectsStore();
    await s.init(d);
    s.tune(params(10));
    s.flushTune();
    await tick();
    expect(update).not.toHaveBeenCalled();
  });

  it('saves a built-in as a scene with the tuned params', async () => {
    const { EffectsStore } = await import('./effects.svelte');
    const d = deps();
    const s = new EffectsStore();
    await s.init(d);
    const name = await s.duplicate('Cyber Lime', params(77));
    const eff = Object.fromEntries(await d.api.listSceneEffects());
    expect((eff[name!].params as { speed: number }).speed).toBe(77);
  });
});

describe('Lighting flows', () => {
  const red = { r: 255, g: 0, b: 0 };
  const p = (colors = [red], speed = 60) => ({ colors, speed, brightness: 80, targets: null, fps: 30, hardware: false });

  it('switches to another scene or effect instantly, without a stop', async () => {
    const { EffectsStore } = await import('./effects.svelte');
    const d = deps();
    const stop = vi.spyOn(d.api, 'stopEffect');
    const s = new EffectsStore();
    await s.init(d);
    await s.applyBuiltin('Cyber Lime');
    await tick();
    expect(s.active?.id).toBe('comet');
    await s.applyBuiltin('Inferno');
    await tick();
    expect(s.active?.id).toBe('fire');
    const { LOOK_TYPES } = await import('../effects');
    await s.start('breathing', p());
    await s.switchType(LOOK_TYPES.find((t) => t.key === 'comet')!);
    expect(s.active?.id).toBe('comet');
    expect(stop).not.toHaveBeenCalled();
  });

  it('keeps colors, speed and brightness when the type changes', async () => {
    const { EffectsStore } = await import('./effects.svelte');
    const { LOOK_TYPES } = await import('../effects');
    const d = deps();
    const s = new EffectsStore();
    await s.init(d);
    await s.start('breathing', p([red], 33));
    await s.switchType(LOOK_TYPES.find((t) => t.key === 'neon_pulse')!);
    const q = s.active!.params as { colors: unknown[]; speed: number; brightness: number };
    expect(q.colors[0]).toEqual(red);
    expect(q.colors).toHaveLength(2);
    expect(q.speed).toBe(33);
    expect(q.brightness).toBe(80);
    await s.switchType(LOOK_TYPES.find((t) => t.key === 'solid')!);
    const sol = (s.active!.params as { colors: unknown[] }).colors;
    expect(sol[0]).toEqual(sol[1]);
    expect(s.active!.id).toBe('static_gradient');
  });

  it('applies color, speed and brightness live through update_effect_params', async () => {
    const { EffectsStore } = await import('./effects.svelte');
    const d = deps();
    const update = vi.spyOn(d.api, 'updateEffectParams');
    const s = new EffectsStore();
    s.tuneOptions = { intervalMs: 100, schedule: (cb) => setTimeout(cb, 0) };
    await s.init(d);
    await s.start('breathing', p());
    s.tune(p([{ r: 0, g: 0, b: 255 }], 10));
    s.flushTune();
    await tick();
    expect(update).toHaveBeenCalledTimes(1);
    expect(update.mock.calls[0][0].colors[0]).toEqual({ r: 0, g: 0, b: 255 });
    expect(update.mock.calls[0][0].speed).toBe(10);
  });

  it('Off stops the effect and On brings the last look back', async () => {
    const { EffectsStore } = await import('./effects.svelte');
    const d = deps();
    const s = new EffectsStore();
    await s.init(d);
    await s.start('fire', p([red], 70));
    await s.setOn(false);
    expect(s.active).toBeNull();
    expect(await d.api.getEffect()).toBeNull();
    await s.setOn(true);
    expect(s.active?.id).toBe('fire');
    expect((s.active!.params as { speed: number }).speed).toBe(70);
  });

  it('stars and unstars scenes', async () => {
    const { EffectsStore } = await import('./effects.svelte');
    const d = deps();
    const s = new EffectsStore();
    await s.init(d);
    expect(s.favorites).toEqual([]);
    await s.toggleFavorite('builtin:Candle');
    expect(s.isFavorite('builtin:Candle')).toBe(true);
    expect(await d.api.getFavorites()).toEqual(['builtin:Candle']);
    await s.toggleFavorite('builtin:Candle');
    expect(s.favorites).toEqual([]);
  });

  it('maps running effects to type chips', async () => {
    const { lookKey } = await import('../effects');
    const a = { r: 1, g: 2, b: 3 };
    expect(lookKey('static_gradient', [a, a])).toBe('solid');
    expect(lookKey('static_gradient', [a, { r: 9, g: 9, b: 9 }])).toBe('gradient');
    expect(lookKey('comet', [a, a])).toBe('comet');
  });
});
