<script lang="ts">
  import { onMount } from 'svelte';
  import { api } from '../lib/backend-ref';
  import { installPawnio, needsPawnio, PAWNIO_URL } from '../lib/pawnio';
  import { openExternal } from '../lib/platform';
  import type { PawnioStatus } from '../lib/setup.gen';
  import { ui } from '../lib/stores/ui.svelte';

  let { onskip, onchange }: { onskip?: () => void; onchange?: (s: PawnioStatus) => void } = $props();

  let status = $state<PawnioStatus | null>(null);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let skipped = $state(false);

  async function refresh(): Promise<void> {
    try {
      status = await api().pawnioStatus();
      onchange?.(status);
    } catch {
      status = null;
    }
  }

  async function install(): Promise<void> {
    busy = true;
    error = null;
    try {
      const r = await installPawnio(api());
      status = r.status;
      onchange?.(r.status);
      if (!r.status.installed) error = 'PawnIO was not installed. Try again, or install it from pawnio.eu.';
      else if (r.restartError) ui.toast(`PawnIO installed. ${r.restartError}`, 'error');
      else ui.toast('PawnIO installed. Motherboard and memory lighting should appear shortly.');
    } catch (e) {
      error = typeof e === 'object' && e && 'message' in e ? String((e as { message: unknown }).message) : 'The install did not finish';
    } finally {
      busy = false;
    }
  }

  function skip(): void {
    skipped = true;
    onskip?.();
  }

  onMount(refresh);
</script>

{#if needsPawnio(status) && !skipped}
  <div class="pn">
    <div class="txt">
      <div class="n">Motherboard &amp; memory lighting needs the PawnIO driver</div>
      <div class="d">
        RAM, motherboard and some graphics card lights are reached through PawnIO, a small free driver. Windows asks for your permission once to install it.
        Skip this and your fans, strips, mouse and keyboard still work.
      </div>
      {#if error}<div class="err">{error}</div>{/if}
    </div>
    <div class="acts">
      <button type="button" class="b pri" disabled={busy} onclick={install}>{busy ? 'Installing…' : 'Install PawnIO'}</button>
      <button type="button" class="b" disabled={busy} onclick={() => openExternal(PAWNIO_URL)}>Open pawnio.eu</button>
      <button type="button" class="b ghost" disabled={busy} onclick={skip}>Skip</button>
    </div>
  </div>
{/if}

<style>
  .pn {
    display: flex;
    flex-direction: column;
    gap: 14px;
    padding: 16px 18px;
    border-radius: 14px;
    background: #ffffff06;
    border: 1px solid var(--hair2);
  }
  .n {
    font-size: 15px;
    font-weight: 500;
  }
  .d {
    font-size: 12px;
    color: var(--t3);
    margin-top: 3px;
    max-width: 60ch;
    line-height: 1.5;
  }
  .err {
    font-size: 12px;
    color: var(--red);
    margin-top: 6px;
  }
  .acts {
    display: flex;
    gap: 8px;
    flex-wrap: wrap;
  }
  .b {
    height: 32px;
    padding: 0 14px;
    font-size: 12px;
    font-weight: 600;
    border-radius: 9px;
    border: 1px solid var(--hair2);
    background: transparent;
  }
  .b.pri {
    background: var(--t1);
    color: #000;
    border-color: var(--t1);
  }
  .b.ghost {
    border-color: transparent;
    color: var(--t3);
  }
  .b:disabled {
    opacity: 0.5;
  }
</style>
