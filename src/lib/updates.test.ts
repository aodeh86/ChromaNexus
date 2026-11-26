import { describe, expect, it, vi } from 'vitest';
import { createMock } from './api.mock';
import type { UpdateInfo } from './api';
import { notesExcerpt, progressPercent, shouldAutoCheck } from './updates';
import type { Deps } from './stores/deps';
import { UpdatesStore } from './stores/updates.svelte';

const DAY = 24 * 60 * 60;
const NEW: UpdateInfo = { version: '0.3.0', notes: '## Fixes\n- Faster scan\n- **Fewer** crashes', date: null };

function setup(update: UpdateInfo | null | 'error') {
  const errors: unknown[] = [];
  const m = createMock({ update });
  const deps: Deps = { api: m.api, events: m.events, onError: (e) => errors.push(e) };
  return { deps, errors, store: new UpdatesStore() };
}

describe('shouldAutoCheck', () => {
  it('respects the setting and the 24 h interval', () => {
    expect(shouldAutoCheck(false, 0, 1000)).toBe(false);
    expect(shouldAutoCheck(true, 0, 1000)).toBe(true);
    expect(shouldAutoCheck(true, 1000, 1000 + DAY - 1)).toBe(false);
    expect(shouldAutoCheck(true, 1000, 1000 + DAY)).toBe(true);
    expect(shouldAutoCheck(true, 5000, 1000)).toBe(true);
  });
});

describe('notesExcerpt', () => {
  it('strips markdown and truncates', () => {
    expect(notesExcerpt(NEW.notes)).toBe('Fixes · Faster scan · Fewer crashes');
    expect(notesExcerpt('x'.repeat(300), 20)).toHaveLength(20);
    expect(notesExcerpt(null)).toBe('');
  });
});

describe('progressPercent', () => {
  it('is null without a total and clamps', () => {
    expect(progressPercent(null)).toBeNull();
    expect(progressPercent({ done: 5, total: null })).toBeNull();
    expect(progressPercent({ done: 50, total: 200 })).toBe(25);
    expect(progressPercent({ done: 300, total: 200 })).toBe(100);
  });
});

describe('UpdatesStore', () => {
  it('reads the app version', async () => {
    const { deps, store } = setup(null);
    await store.init(deps);
    expect(store.version).toBe('0.1.2');
  });

  it('announces an update and records the check time', async () => {
    const { deps, store } = setup(NEW);
    const remember = vi.fn();
    await store.init(deps);
    store.startAuto(() => ({ enabled: false, last: 0 }), remember);
    store.stopAuto();
    await store.check(false, () => 4242);
    expect(store.phase).toBe('available');
    expect(store.info?.version).toBe('0.3.0');
    expect(store.showBanner).toBe(true);
    store.dismiss();
    expect(store.showBanner).toBe(false);
  });

  it('manual check with nothing new says up to date; silent check does not', async () => {
    const a = setup(null);
    await a.store.init(a.deps);
    await a.store.check(true);
    expect(a.store.upToDate).toBe(true);
    const b = setup(null);
    await b.store.init(b.deps);
    await b.store.check(false);
    expect(b.store.upToDate).toBe(false);
  });

  it('shows errors only for manual checks', async () => {
    const a = setup('error');
    await a.store.init(a.deps);
    await a.store.check(false);
    expect(a.errors).toHaveLength(0);
    expect(a.store.phase).toBe('idle');
    await a.store.check(true);
    expect(a.errors).toHaveLength(1);
    expect(a.store.phase).toBe('idle');
  });

  it('auto check fires after the delay only when due', async () => {
    vi.useFakeTimers();
    try {
      const { deps, store } = setup(NEW);
      await store.init(deps);
      const remember = vi.fn();
      store.startAuto(() => ({ enabled: true, last: 0 }), remember, 10_000, () => 777);
      await vi.advanceTimersByTimeAsync(9_000);
      expect(store.phase).toBe('idle');
      await vi.advanceTimersByTimeAsync(2_000);
      await vi.advanceTimersByTimeAsync(500);
      expect(store.phase).toBe('available');
      expect(remember).toHaveBeenCalledWith(777);

      const other = setup(NEW);
      await other.store.init(other.deps);
      other.store.startAuto(() => ({ enabled: true, last: 700 }), vi.fn(), 10, () => 777);
      await vi.advanceTimersByTimeAsync(1_000);
      expect(other.store.phase).toBe('idle');
    } finally {
      vi.useRealTimers();
    }
  });

  it('installs with progress and reports failures', async () => {
    const { deps, store } = setup(NEW);
    await store.init(deps);
    await store.check(true);
    const seen: Array<number | null> = [];
    const spy = vi.spyOn(deps.api, 'installUpdate').mockImplementation(async (cb) => {
      cb({ done: 5, total: 10 });
      seen.push(store.progress?.done ?? null);
    });
    await store.install();
    expect(seen).toEqual([5]);
    expect(store.phase).toBe('downloading');
    spy.mockRejectedValueOnce(new Error('disk full'));
    store.phase = 'available';
    await store.install();
    expect(store.phase).toBe('available');
    expect(store.progress).toBeNull();
  });
});
