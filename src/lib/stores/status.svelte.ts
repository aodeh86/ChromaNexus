// Backend connection status. Author: Adel Odeh (AO).
import { backendLabel } from '../leds';
import type { BackendStatus, Hint } from '../types.gen';
import type { Deps, Unlisten } from './deps';

export type StatusKind = 'connected' | 'connecting' | 'unavailable' | 'disabled';

export function statusKind(s: BackendStatus | undefined): StatusKind {
  if (!s || s === 'Disabled') return 'disabled';
  if (s === 'Connecting') return 'connecting';
  if ('Connected' in s) return 'connected';
  return 'unavailable';
}

export function statusText(s: BackendStatus | undefined): string {
  if (!s) return 'unknown';
  if (s === 'Disabled') return 'disabled';
  if (s === 'Connecting') return 'connecting';
  if ('Connected' in s) return s.Connected.detail || 'connected';
  return 'unavailable';
}

export function statusReason(s: BackendStatus | undefined): string | null {
  return s && typeof s === 'object' && 'Unavailable' in s ? s.Unavailable.reason : null;
}

export function statusHint(s: BackendStatus | undefined): Hint | null {
  return s && typeof s === 'object' && 'Unavailable' in s ? s.Unavailable.hint : null;
}

export class StatusStore {
  items = $state<Array<{ id: string; status: BackendStatus }>>([]);

  async init(deps: Deps): Promise<Unlisten> {
    const un = await deps.events.onBackendStatus((e) => this.set(e.backend, e.status));
    try {
      for (const [id, status] of await deps.api.backendStatus()) this.set(id, status);
    } catch (e) {
      deps.onError?.(e);
    }
    return un;
  }

  set(id: string, status: BackendStatus): void {
    const i = this.items.findIndex((x) => x.id === id);
    if (i < 0) this.items = [...this.items, { id, status }];
    else this.items[i] = { id, status };
  }

  get(id: string): BackendStatus | undefined {
    return this.items.find((x) => x.id === id)?.status;
  }

  label(id: string): string {
    return backendLabel(id);
  }

  /** True when OpenRGB is missing and the UI should show the setup guide. */
  get needsOpenRgbSetup(): boolean {
    return statusHint(this.get('openrgb')) === 'InstallOpenRgb';
  }
}

export const statusStore = new StatusStore();
