// View routing, toasts and the accent override. Author: Adel Odeh (AO).
import type { Color } from '../types.gen';

export type Route = 'devices' | 'lighting' | 'sync' | 'settings';

export interface Toast {
  id: number;
  text: string;
  kind: 'info' | 'error';
  /** Optional button shown next to the text (for example "Show in folder"). */
  action?: { label: string; run: () => void };
}

export function errorText(e: unknown): string {
  if (typeof e === 'string') return e;
  if (e && typeof e === 'object' && 'message' in e) return String((e as { message: unknown }).message);
  return 'Something went wrong';
}

export class UiStore {
  route = $state<Route>('devices');
  toasts = $state<Toast[]>([]);
  /** A view may pin the ambient accent (Sync does). */
  accentOverride = $state<Color | null>(null);
  mock = $state(false);
  #seq = 0;

  go(r: Route): void {
    this.route = r;
  }

  toast(text: string, kind: Toast['kind'] = 'info', ms = 3600, action?: Toast['action']): void {
    const id = ++this.#seq;
    this.toasts = [...this.toasts.slice(-2), { id, text, kind, action }];
    setTimeout(() => this.dismiss(id), ms);
  }

  error(e: unknown): void {
    this.toast(errorText(e), 'error', 5200);
  }

  dismiss(id: number): void {
    this.toasts = this.toasts.filter((t) => t.id !== id);
  }
}

export const ui = new UiStore();
