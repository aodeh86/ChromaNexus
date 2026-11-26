<script lang="ts">
  import { sceneLines } from '../lib/leds';
  import { devicesStore as store } from '../lib/stores/devices.svelte';
  import { profilesStore } from '../lib/stores/profiles.svelte';
  import { statusKind, statusStore } from '../lib/stores/status.svelte';
  import ConflictBanner from './ConflictBanner.svelte';
  import DeviceDetail from './DeviceDetail.svelte';
  import DeviceList from './DeviceList.svelte';

  const lines = $derived(sceneLines(profilesStore.active ?? 'Custom'));
  const sync = $derived(
    store.devices.some((d) => !d.available)
      ? 'Partial'
      : statusStore.items.some((s) => statusKind(s.status) === 'connected')
        ? 'Synced'
        : 'Offline'
  );
</script>

<main>
  <div class="hero">
    <div>
      <div class="k">Active scene</div>
      <div class="scene dots">
        {lines[0]}{#if lines[1]}<br />{lines[1]}{/if}
      </div>
    </div>
    <div class="meta">
      <b>{store.count}</b> devices<br />
      <b>{store.ledTotal}</b> LEDs<br />
      {sync}
    </div>
  </div>
  <ConflictBanner />
  <DeviceList />
</main>

{#if store.selected}
  {#key store.selected.id}
    <DeviceDetail device={store.selected} />
  {/key}
{/if}

<style>
  main {
    padding: 30px 34px;
    position: relative;
    display: flex;
    flex-direction: column;
    overflow-y: auto;
    min-width: 0;
  }
  .hero {
    display: flex;
    align-items: flex-end;
    justify-content: space-between;
    margin-bottom: 28px;
    padding-right: 6px;
  }
  .scene {
    font-size: 64px;
    line-height: 0.95;
    margin-top: 10px;
  }
  .meta {
    text-align: right;
    font-size: 13px;
    color: var(--t2);
    line-height: 1.8;
  }
  .meta b {
    color: var(--t1);
    font-weight: 500;
  }
</style>
