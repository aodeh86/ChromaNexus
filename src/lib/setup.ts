// Pure logic of the first-run wizard. Author: Adel Odeh (AO).
import type { Conflict } from './conflicts.gen';
import type { SetupState } from './setup.gen';
import type { Device, Zone } from './types.gen';

export interface StepInfo {
  id: 'engine' | 'apps' | 'devices' | 'test' | 'look';
  title: string;
  hint: string;
  heading: string;
}

export const STEPS: StepInfo[] = [
  { id: 'engine', title: 'Lighting engine', hint: 'Start the lighting driver', heading: 'LIGHTING ENGINE' },
  { id: 'apps', title: 'Other RGB apps', hint: 'Free your devices', heading: 'OTHER RGB APPS' },
  { id: 'devices', title: 'Find devices', hint: 'Detect and size everything', heading: 'FIND DEVICES' },
  { id: 'test', title: 'Light test', hint: 'Make sure everything responds', heading: 'LIGHT TEST' },
  { id: 'look', title: 'Pick your look', hint: 'Choose a starting color', heading: 'PICK YOUR LOOK' }
];

export interface Flow {
  /** Index of the step on screen. */
  current: number;
  done: boolean[];
}

export const initialFlow = (): Flow => ({ current: 0, done: STEPS.map(() => false) });

/** First step that is not finished (the furthest the user may jump to). */
export const frontier = (f: Flow): number => {
  const i = f.done.indexOf(false);
  return i < 0 ? STEPS.length - 1 : i;
};

/** Marks a step done and moves on when it was the one on screen. */
export function complete(f: Flow, i: number): Flow {
  const done = f.done.map((d, k) => d || k === i);
  const current = f.current === i ? Math.min(i + 1, STEPS.length - 1) : f.current;
  return { current, done };
}

/** Steps can be revisited once reached, never skipped ahead. */
export const canGoto = (f: Flow, i: number): boolean => i >= 0 && i < STEPS.length && i <= frontier(f);

export function goto(f: Flow, i: number): Flow {
  return canGoto(f, i) ? { ...f, current: i } : f;
}

export const back = (f: Flow): Flow => ({ ...f, current: Math.max(0, f.current - 1) });

export const isFinished = (f: Flow): boolean => f.done.every(Boolean);

/** Apps with warnings (for example audio routing) and apps that cannot be closed default to "keep". */
export const defaultKeep = (c: Conflict): boolean => !c.closable || c.warnings.length > 0;

/** App ids the "Close selected" button will close. */
export function closeSelection(list: Conflict[], keep: Record<string, boolean>): string[] {
  return list.filter((c) => c.closable && !(keep[c.app_id] ?? defaultKeep(c))).map((c) => c.app_id);
}

/**
 * New "always close" state after step 2: closed apps join the list when requested; warned
 * apps are only allowed when the user explicitly chose to close them.
 */
export function withAlwaysClose(state: SetupState, list: Conflict[], closed: string[], always: boolean): SetupState {
  if (!always) return state;
  const add = (base: string[], ids: string[]) => [...base, ...ids.filter((x) => !base.includes(x))];
  const warned = closed.filter((id) => list.find((c) => c.app_id === id)?.warnings.length);
  return { ...state, always_close: add(state.always_close, closed), allow_warned: add(state.allow_warned, warned) };
}

export const channelCount = (devices: Device[]): number => devices.reduce((n, d) => n + d.zones.length, 0);

/** Devices the light test writes to, in order; the rest are skipped. */
/** The device has a hardware Static mode, so single-color compatibility mode can light it. */
export const hasStaticMode = (d: Device): boolean => d.modes.some((m) => m.name.toLowerCase() === 'static');

export const testable = (d: Device): boolean => d.available && d.led_count > 0 && d.zones.length > 0;

/** Channels of a device in the order the guided fix lights them. */
export const fixChannels = (d: Device): Zone[] => d.zones;

/** "Channel 3" label, 1-based by position. */
export const channelLabel = (d: Device, i: number): string => {
  const z = d.zones[i];
  return z ? `Channel ${i + 1} (${z.name})` : `Channel ${i + 1}`;
};

export type TestPhase = 'idle' | 'running' | 'ask' | 'pick' | 'fix' | 'found' | 'none';

export type FixAnswer = 'lit' | 'dark';

/** Next fix state after the user answers "Is anything lit now?". */
export function fixNext(index: number, total: number, answer: FixAnswer): { phase: 'fix' | 'found' | 'none'; index: number } {
  if (answer === 'lit') return { phase: 'found', index };
  return index + 1 < total ? { phase: 'fix', index: index + 1 } : { phase: 'none', index };
}

export const SETUP_COLOR = { r: 123, g: 92, b: 255 };
