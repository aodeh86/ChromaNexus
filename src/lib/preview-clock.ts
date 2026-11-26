// One shared animation clock for every effect preview. Author: Adel Odeh (AO).
//
// Previews cost nothing while idle: the loop runs only while at least one preview is on screen,
// the window is visible and the user has not asked for reduced motion. It ticks at about 20 fps.

export interface ClockEnv {
  raf: (cb: (now: number) => void) => number;
  cancel: (id: number) => void;
  /** Milliseconds, monotonic. */
  now: () => number;
  hidden: () => boolean;
  reducedMotion: () => boolean;
  /** Called whenever visibility or the motion preference may have changed. */
  onChange: (cb: () => void) => () => void;
}

export type Tick = (seconds: number) => void;

/** Time shown when motion is off: a pleasant, fixed frame. */
export const STILL_TIME = 2.4;

const FRAME_MS = 50;

export function createClock(env: ClockEnv) {
  const subs = new Set<Tick>();
  let handle: number | null = null;
  let last = 0;
  let time = 0;
  let off: (() => void) | null = null;

  const canRun = () => subs.size > 0 && !env.hidden() && !env.reducedMotion();

  function frame(now: number): void {
    handle = null;
    if (!canRun()) return;
    const dt = now - last;
    if (dt >= FRAME_MS) {
      time += Math.min(dt, 250) / 1000;
      last = now;
      for (const s of [...subs]) s(time);
    }
    handle = env.raf(frame);
  }

  function sync(): void {
    if (canRun()) {
      if (handle === null) {
        last = env.now();
        handle = env.raf(frame);
      }
    } else if (handle !== null) {
      env.cancel(handle);
      handle = null;
    }
    // Still frame for everyone when motion is off.
    if (env.reducedMotion() && !env.hidden()) for (const s of [...subs]) s(STILL_TIME);
  }

  return {
    /** Subscribe; the callback gets the clock in seconds. Returns the unsubscribe function. */
    subscribe(cb: Tick): () => void {
      subs.add(cb);
      if (subs.size === 1) off = env.onChange(sync);
      cb(env.reducedMotion() ? STILL_TIME : time);
      sync();
      return () => {
        subs.delete(cb);
        if (subs.size === 0) {
          off?.();
          off = null;
          sync();
        }
      };
    },
    get running(): boolean {
      return handle !== null;
    },
    get size(): number {
      return subs.size;
    }
  };
}

function browserEnv(): ClockEnv {
  const mq = typeof matchMedia === 'function' ? matchMedia('(prefers-reduced-motion: reduce)') : null;
  return {
    raf: (cb) => requestAnimationFrame(cb),
    cancel: (id) => cancelAnimationFrame(id),
    now: () => performance.now(),
    hidden: () => typeof document !== 'undefined' && document.hidden,
    reducedMotion: () => !!mq?.matches,
    onChange: (cb) => {
      document.addEventListener('visibilitychange', cb);
      mq?.addEventListener('change', cb);
      return () => {
        document.removeEventListener('visibilitychange', cb);
        mq?.removeEventListener('change', cb);
      };
    }
  };
}

let shared: ReturnType<typeof createClock> | null = null;

/** The app-wide clock (created on first use, browser only). */
export function previewClock(): ReturnType<typeof createClock> {
  return (shared ??= createClock(browserEnv()));
}
