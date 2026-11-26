// PawnIO driver helpers (RAM, motherboard and GPU lighting). Author: Adel Odeh (AO).
import type { Api } from './api';
import type { PawnioStatus } from './setup.gen';

export const PAWNIO_URL = 'https://pawnio.eu';

/** True when the card asking for the driver should show. */
export const needsPawnio = (s: PawnioStatus | null): boolean => s !== null && !s.installed;

export interface InstallResult {
  status: PawnioStatus;
  /** Why OpenRGB could not be restarted with administrator rights, if it could not. */
  restartError: string | null;
}

const messageOf = (e: unknown): string =>
  typeof e === 'object' && e && 'message' in e ? String((e as { message: unknown }).message) : 'Something went wrong';

/**
 * Install the driver, then restart OpenRGB with administrator rights (the existing SMBus
 * start) so it loads PawnIO, and rescan. A failed restart is reported, not thrown: the driver
 * is installed either way.
 */
export async function installPawnio(
  api: Pick<Api, 'pawnioInstall' | 'setupStartEngine' | 'rescan'>
): Promise<InstallResult> {
  const status = await api.pawnioInstall();
  if (!status.installed) return { status, restartError: null };
  try {
    await api.setupStartEngine(true);
    return { status, restartError: null };
  } catch (e) {
    try {
      await api.rescan();
    } catch {
      /* the rescan is a nudge only */
    }
    return { status, restartError: messageOf(e) };
  }
}

/** `ChromaNexus-diagnostics-YYYYMMDD-HHMM.zip` in local time. */
export function diagnosticsFileName(d: Date = new Date()): string {
  const p = (n: number) => String(n).padStart(2, '0');
  return `ChromaNexus-diagnostics-${d.getFullYear()}${p(d.getMonth() + 1)}${p(d.getDate())}-${p(d.getHours())}${p(d.getMinutes())}.zip`;
}
