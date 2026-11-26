<script lang="ts">
  import { isYielded, shortAppName } from '../lib/conflicts';
  import { conflictsStore as store } from '../lib/stores/conflicts.svelte';
  import { devicesStore } from '../lib/stores/devices.svelte';
  import BiosReinstallNote from './BiosReinstallNote.svelte';
  import CloseAppDialog from './CloseAppDialog.svelte';

  let closing = $state<string | null>(null);

  const name = (id: string) => devicesStore.devices.find((d) => d.id === id)?.name ?? id;
  const affects = (ids: string[]) => (ids.length ? ids.map(name).join(', ') : 'No device right now, but it can interfere');
</script>

{#if store.visible.length > 0}
  <div class="banners" role="region" aria-label="Software conflicts">
    {#each store.visible as c (c.app_id)}
      {@const yielded = isYielded(c, store.settings)}
      <div class="banner">
        <div class="body">
          <div class="head">
            <span class="dot" class:block={c.severity === 'Block'} aria-hidden="true"></span>
            <span class="t">{c.name} is running</span>
            {#if yielded && c.affected_devices.length}<span class="badge">Devices paused</span>{/if}
          </div>
          <div class="sub aff">Affects: <b>{affects(c.affected_devices)}</b></div>
          <div class="sub fix">{c.fix.text}</div>
          <BiosReinstallNote conflict={c} />
        </div>
        <div class="btns">
          {#if c.closable}
            <button type="button" class="btn sm primary" onclick={() => (closing = c.app_id)}>Close {shortAppName(c.name)}</button>
          {/if}
          {#if !yielded}
            <button type="button" class="btn sm primary" onclick={() => store.setAppMode(c.app_id, 'YieldDevices')}>Yield devices</button>
          {/if}
          <button type="button" class="btn sm" onclick={() => store.setAppMode(c.app_id, 'Ignore')}>Ignore</button>
          <button type="button" class="btn sm" onclick={() => store.dismiss(c.app_id)}>Dismiss</button>
          <button type="button" class="btn sm ghost" onclick={() => store.rescan()}>Rescan</button>
        </div>
      </div>
    {/each}
  </div>
{/if}

{#if closing}
  <CloseAppDialog appId={closing} onclose={() => (closing = null)} />
{/if}

<style>
  .banners {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin-bottom: 16px;
  }
  .banner {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 18px;
    padding: 14px 18px;
    border-radius: var(--r-lg);
    background: var(--fill-2);
    border: 1px solid var(--hair2);
  }
  .head {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--t2);
    flex: none;
  }
  .dot.block {
    background: var(--red);
  }
  .t {
    font-size: 14px;
    font-weight: 500;
  }
  .aff {
    margin-top: 4px;
  }
  .aff b {
    color: var(--t2);
    font-weight: 500;
  }
  .fix {
    margin-top: 2px;
  }
  .btns {
    display: flex;
    gap: 6px;
    flex-wrap: wrap;
    justify-content: flex-end;
    flex: none;
    max-width: 260px;
  }
</style>
