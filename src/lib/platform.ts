// Thin shims over Tauri-only features with graceful browser fallbacks. Author: Adel Odeh (AO).
import { invoke } from '@tauri-apps/api/core';

export const isTauri = (): boolean => typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

/** Opens a URL or protocol (https:, ms-settings:) in the system handler. */
export async function openExternal(url: string): Promise<void> {
  if (isTauri()) {
    try {
      const { openUrl } = await import('@tauri-apps/plugin-opener');
      await openUrl(url);
      return;
    } catch {
      try {
        await invoke('plugin:opener|open_url', { url });
        return;
      } catch {
        /* plugin missing: fall through to the webview */
      }
    }
  }
  window.open(url, '_blank', 'noopener');
}

/** Opens the folder holding `path` with the file selected. */
export async function revealInFolder(path: string): Promise<void> {
  if (!isTauri()) return;
  const { revealItemInDir } = await import('@tauri-apps/plugin-opener');
  await revealItemInDir(path);
}

export interface PickOptions {
  title?: string;
  filters?: Array<{ name: string; extensions: string[] }>;
  defaultPath?: string;
}

/** File picker via the dialog plugin. Returns undefined when no dialog is available. */
export async function pickFile(opts: PickOptions = {}): Promise<string | null | undefined> {
  if (!isTauri()) return undefined;
  try {
    const { open } = await import('@tauri-apps/plugin-dialog');
    const r = await open({ ...opts, multiple: false, directory: false });
    return typeof r === 'string' ? r : null;
  } catch {
    return undefined;
  }
}

export async function pickSavePath(opts: PickOptions = {}): Promise<string | null | undefined> {
  if (!isTauri()) return undefined;
  try {
    const { save } = await import('@tauri-apps/plugin-dialog');
    return (await save(opts)) ?? null;
  } catch {
    return undefined;
  }
}

type WindowAction = 'minimize' | 'hide';

export async function windowAction(action: WindowAction): Promise<void> {
  if (!isTauri()) return;
  const { getCurrentWindow } = await import('@tauri-apps/api/window');
  const w = getCurrentWindow();
  if (action === 'minimize') await w.minimize();
  else await w.hide();
}
