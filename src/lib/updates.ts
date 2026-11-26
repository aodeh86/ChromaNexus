// Pure update logic: when to auto-check, how to show notes and progress. Author: Adel Odeh (AO).
import type { UpdateProgress } from './api';

export const AUTO_CHECK_DELAY_MS = 10_000;
export const AUTO_CHECK_INTERVAL_S = 24 * 60 * 60;

/** Auto-check runs when enabled and the last check is more than a day old (or the clock went back). */
export function shouldAutoCheck(enabled: boolean, lastCheckS: number, nowS: number): boolean {
  if (!enabled) return false;
  if (lastCheckS <= 0 || lastCheckS > nowS) return true;
  return nowS - lastCheckS >= AUTO_CHECK_INTERVAL_S;
}

/** First lines of the release notes, markdown marks stripped, cut at `max` characters. */
export function notesExcerpt(notes: string | null, max = 160): string {
  if (!notes) return '';
  const text = notes
    .split(/\r?\n/)
    .map((l) => l.replace(/^\s*(#{1,6}\s+|[-*+]\s+|>\s*)/, '').replace(/[*_`]/g, '').trim())
    .filter(Boolean)
    .join(' · ');
  return text.length > max ? `${text.slice(0, max - 1).trimEnd()}…` : text;
}

/** Whole percent 0..100, or null when the total size is unknown. */
export function progressPercent(p: UpdateProgress | null): number | null {
  if (!p || !p.total || p.total <= 0) return null;
  return Math.max(0, Math.min(100, Math.round((p.done / p.total) * 100)));
}
