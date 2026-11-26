import { describe, expect, it, vi } from 'vitest';
import { createCoalescer } from './coalesce';

function harness() {
  let t = 0;
  const queue: Array<() => void> = [];
  const co = createCoalescer({ now: () => t, schedule: (cb) => queue.push(cb), intervalMs: 34 });
  const frame = (dt = 16) => {
    t += dt;
    queue.splice(0).forEach((cb) => cb());
  };
  return { co, frame };
}

describe('coalescer', () => {
  it('keeps only the latest call per key', () => {
    const { co, frame } = harness();
    const f = vi.fn();
    for (let i = 0; i < 10; i++) co.submit('a', () => f(i));
    frame();
    expect(f).toHaveBeenCalledTimes(1);
    expect(f).toHaveBeenCalledWith(9);
  });

  it('never exceeds ~30 calls per second per key', () => {
    const { co, frame } = harness();
    const f = vi.fn();
    let i = 0;
    for (let ms = 0; ms < 1000; ms += 16) {
      co.submit('a', () => f(i++));
      frame();
    }
    expect(f.mock.calls.length).toBeLessThanOrEqual(30);
    expect(f.mock.calls.length).toBeGreaterThan(15);
  });

  it('delivers the trailing value', () => {
    const { co, frame } = harness();
    const f = vi.fn();
    co.submit('a', () => f(1));
    frame();
    co.submit('a', () => f(2));
    frame();
    expect(f).toHaveBeenCalledTimes(1);
    frame();
    frame();
    expect(f).toHaveBeenLastCalledWith(2);
  });

  it('flush sends immediately and keys are independent', () => {
    const { co } = harness();
    const a = vi.fn();
    const b = vi.fn();
    co.submit('a', a);
    co.submit('b', b);
    co.flush('a');
    expect(a).toHaveBeenCalledTimes(1);
    expect(b).not.toHaveBeenCalled();
    co.flush();
    expect(b).toHaveBeenCalledTimes(1);
    expect(co.pending()).toBe(0);
  });

  it('keeps one call per key in flight and lands the latest value last', async () => {
    const { co, frame } = harness();
    const sent: number[] = [];
    const releases: Array<() => void> = [];
    const slow = (v: number) => () =>
      new Promise<void>((res) => {
        sent.push(v);
        releases.push(res);
      });
    co.submit('a', slow(1));
    frame();
    expect(sent).toEqual([1]);
    co.submit('a', slow(2));
    co.submit('a', slow(3));
    frame(40);
    frame(40);
    expect(sent).toEqual([1]); // 1 has not settled: nothing overtakes it
    releases[0]();
    await Promise.resolve();
    await Promise.resolve();
    frame(40);
    expect(sent).toEqual([1, 3]); // the superseded 2 is dropped, 3 lands last
    releases[1]();
    await Promise.resolve();
    await Promise.resolve();
    frame(40);
    expect(sent).toEqual([1, 3]);
    expect(co.pending()).toBe(0);
  });

  it('flush waits for the in-flight call, then sends at once', async () => {
    const { co, frame } = harness();
    const sent: number[] = [];
    let release: () => void = () => {};
    co.submit('a', () => {
      sent.push(1);
      return new Promise<void>((res) => (release = res));
    });
    frame();
    co.submit('a', () => sent.push(2));
    co.flush('a');
    expect(sent).toEqual([1]);
    release();
    await Promise.resolve();
    await Promise.resolve();
    expect(sent).toEqual([1, 2]);
  });

  it('a failed call frees the key', async () => {
    const onError = vi.fn();
    let t = 0;
    const queue: Array<() => void> = [];
    const co = createCoalescer({ onError, now: () => t, schedule: (cb) => queue.push(cb) });
    co.submit('a', () => Promise.reject(new Error('x')));
    t += 16;
    queue.splice(0).forEach((cb) => cb());
    const f = vi.fn();
    co.submit('a', f);
    await Promise.resolve();
    await Promise.resolve();
    t += 100;
    queue.splice(0).forEach((cb) => cb());
    expect(onError).toHaveBeenCalled();
    expect(f).toHaveBeenCalledTimes(1);
  });

  it('reports async errors', async () => {
    const onError = vi.fn();
    const co = createCoalescer({ onError, schedule: (cb) => cb() });
    co.submit('a', () => Promise.reject(new Error('x')));
    await Promise.resolve();
    await Promise.resolve();
    expect(onError).toHaveBeenCalled();
  });
});
