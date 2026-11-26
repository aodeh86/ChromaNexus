// Per-key write coalescing: keeps only the latest pending call per key and
// limits each key to about 30 calls/s. At most one call per key is in flight:
// the next pending call is sent only after the previous promise settled, so
// writes never reorder and the latest value always lands last.
// Author: Adel Odeh (AO).

export interface CoalescerOptions {
  /** Minimum gap between two sends of the same key. 34ms keeps us at <=30/s. */
  intervalMs?: number;
  now?: () => number;
  schedule?: (cb: () => void) => void;
  onError?: (e: unknown) => void;
}

export interface Coalescer {
  submit(key: string, fn: () => unknown): void;
  /** Send the pending call for `key` (or all keys) immediately. */
  flush(key?: string): void;
  pending(): number;
  dispose(): void;
}

const defaultSchedule = (cb: () => void): void => {
  if (typeof requestAnimationFrame === 'function') requestAnimationFrame(() => cb());
  else setTimeout(cb, 16);
};

export function createCoalescer(opts: CoalescerOptions = {}): Coalescer {
  const interval = opts.intervalMs ?? 34;
  const now = opts.now ?? (() => Date.now());
  const schedule = opts.schedule ?? defaultSchedule;
  const pending = new Map<string, () => unknown>();
  const last = new Map<string, number>();
  /** Keys with a call that has not settled yet. */
  const inflight = new Set<string>();
  /** Keys whose pending call should go out the moment the in-flight one settles. */
  const flushAfter = new Set<string>();
  let scheduled = false;
  let dead = false;

  const settled = (key: string): void => {
    inflight.delete(key);
    if (dead || !pending.has(key)) {
      flushAfter.delete(key);
      return;
    }
    if (flushAfter.delete(key)) {
      const fn = pending.get(key)!;
      pending.delete(key);
      run(key, fn);
    } else {
      arm();
    }
  };

  const run = (key: string, fn: () => unknown): void => {
    last.set(key, now());
    try {
      const r = fn();
      if (r && typeof (r as Promise<unknown>).then === 'function') {
        inflight.add(key);
        (r as Promise<unknown>).then(
          () => settled(key),
          (e) => {
            opts.onError?.(e);
            settled(key);
          }
        );
      }
    } catch (e) {
      opts.onError?.(e);
    }
  };

  const arm = (): void => {
    if (scheduled || dead) return;
    scheduled = true;
    schedule(tick);
  };

  function tick(): void {
    scheduled = false;
    if (dead) return;
    const t = now();
    for (const [key, fn] of [...pending]) {
      // Busy keys are re-armed when their in-flight call settles.
      if (inflight.has(key)) continue;
      const prev = last.get(key);
      if (prev === undefined || t - prev >= interval) {
        pending.delete(key);
        run(key, fn);
      }
    }
    if ([...pending.keys()].some((k) => !inflight.has(k))) arm();
  }

  return {
    submit(key, fn) {
      if (dead) return;
      pending.set(key, fn);
      arm();
    },
    flush(key) {
      for (const [k, fn] of [...pending]) {
        if (key !== undefined && k !== key) continue;
        if (inflight.has(k)) {
          flushAfter.add(k);
          continue;
        }
        pending.delete(k);
        run(k, fn);
      }
    },
    pending: () => pending.size,
    dispose() {
      dead = true;
      pending.clear();
      flushAfter.clear();
    }
  };
}
