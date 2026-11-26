<script lang="ts">
  import { api } from '../lib/backend-ref';
  import { openExternal, pickFile } from '../lib/platform';
  import { settingsStore } from '../lib/stores/settings.svelte';
  import { ui } from '../lib/stores/ui.svelte';

  let busy = $state(false);
  let manual = $state(false);
  let path = $state('');

  async function locate(): Promise<void> {
    busy = true;
    try {
      const found = await api().openrgbLocate();
      if (found) {
        await settingsStore.updateOpenRgb({ exe_path: found });
        ui.toast('OpenRGB found. Starting it now.');
        await api().openrgbLaunch();
      } else {
        await browse();
      }
    } catch (e) {
      ui.error(e);
    } finally {
      busy = false;
    }
  }

  async function browse(): Promise<void> {
    const p = await pickFile({ title: 'Select OpenRGB.exe', filters: [{ name: 'OpenRGB', extensions: ['exe'] }] });
    if (p === undefined) manual = true;
    else if (p) await use(p);
  }

  async function use(p: string): Promise<void> {
    const v = p.trim();
    if (!v) return;
    await settingsStore.updateOpenRgb({ exe_path: v });
    manual = false;
    try {
      await api().openrgbLaunch();
    } catch (e) {
      ui.error(e);
    }
  }
</script>

<section class="guide card">
  <div class="k">Setup</div>
  <h3>OpenRGB is not installed</h3>
  <p class="sub">
    Chroma Nexus talks to your motherboard, memory, GPU and most keyboards and mice through OpenRGB, a free
    open-source driver layer. Install it once, then come back. Chroma Nexus starts it quietly in the background.
  </p>
  <div class="actions">
    <button type="button" class="btn primary" onclick={() => openExternal('https://openrgb.org')}>Get OpenRGB</button>
    <button type="button" class="btn" disabled={busy} onclick={locate}>Find on this PC</button>
    <button type="button" class="btn ghost" onclick={browse}>Browse for OpenRGB.exe</button>
  </div>
  {#if manual}
    <form
      class="manual"
      onsubmit={(e) => {
        e.preventDefault();
        use(path);
      }}
    >
      <input class="field mono" placeholder="C:\Program Files\OpenRGB\OpenRGB.exe" bind:value={path} />
      <button type="submit" class="btn">Use this path</button>
    </form>
  {/if}
  <p class="sub foot">Already installed somewhere unusual? Use Browse and point to OpenRGB.exe.</p>
</section>

<style>
  .guide {
    padding: 26px 28px;
    display: flex;
    flex-direction: column;
    gap: 12px;
    max-width: 640px;
  }
  h3 {
    font-size: 20px;
    font-weight: 500;
    letter-spacing: -0.01em;
  }
  p {
    max-width: 52ch;
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
    margin-top: 6px;
  }
  .manual {
    display: flex;
    gap: 10px;
  }
  .manual .field {
    flex: 1;
  }
  .foot {
    margin-top: 2px;
  }
</style>
