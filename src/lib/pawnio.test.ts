import { describe, expect, it, vi } from 'vitest';
import { createMock } from './api.mock';
import { diagnosticsFileName, installPawnio, needsPawnio } from './pawnio';

describe('pawnio', () => {
  it('asks for the driver only when it is known to be missing', () => {
    expect(needsPawnio(null)).toBe(false);
    expect(needsPawnio({ installed: false, running: false })).toBe(true);
    expect(needsPawnio({ installed: true, running: false })).toBe(false);
  });

  it('installs, then restarts OpenRGB elevated', async () => {
    const { api } = createMock();
    const start = vi.spyOn(api, 'setupStartEngine');
    const r = await installPawnio({
      pawnioInstall: async () => ({ installed: true, running: true }),
      setupStartEngine: api.setupStartEngine,
      rescan: api.rescan
    });
    expect(r).toEqual({ status: { installed: true, running: true }, restartError: null });
    expect(start).toHaveBeenCalledWith(true);
  });

  it('keeps going when the restart fails', async () => {
    const rescan = vi.fn(async () => {});
    const r = await installPawnio({
      pawnioInstall: async () => ({ installed: true, running: false }),
      setupStartEngine: async () => {
        throw { code: 'spawn', message: 'OpenRGB is already running' };
      },
      rescan
    });
    expect(r.status.installed).toBe(true);
    expect(r.restartError).toBe('OpenRGB is already running');
    expect(rescan).toHaveBeenCalled();
  });

  it('does not restart when nothing was installed', async () => {
    const start = vi.fn();
    const r = await installPawnio({
      pawnioInstall: async () => ({ installed: false, running: false }),
      setupStartEngine: start,
      rescan: async () => {}
    });
    expect(r.status.installed).toBe(false);
    expect(start).not.toHaveBeenCalled();
  });

  it('names the diagnostics file by local time', () => {
    expect(diagnosticsFileName(new Date(2026, 10, 5, 9, 7))).toBe('ChromaNexus-diagnostics-20261105-0907.zip');
  });
});
