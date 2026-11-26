<script lang="ts">
  import { devicesStore } from '../lib/stores/devices.svelte';
  import { effectsStore } from '../lib/stores/effects.svelte';
  import { profilesStore } from '../lib/stores/profiles.svelte';
  import { ui, type Route } from '../lib/stores/ui.svelte';
  import BackendStatus from './BackendStatus.svelte';

  const pad = (n: number) => String(n).padStart(2, '0');

  const items: Array<{ id: Route; label: string; count?: () => string }> = [
    { id: 'devices', label: 'Devices', count: () => pad(devicesStore.count) },
    { id: 'lighting', label: 'Lighting', count: () => (effectsStore.active ? 'ON' : pad(profilesStore.list.length)) },
    { id: 'sync', label: 'Sync' },
    { id: 'settings', label: 'Settings' }
  ];
</script>

<nav>
  <div class="brand dots" aria-label="Chroma Nexus">CHROMA<br />NEXUS<i></i></div>
  <div class="links">
    {#each items as it (it.id)}
      <button type="button" class:on={ui.route === it.id} aria-current={ui.route === it.id ? 'page' : undefined} onclick={() => ui.go(it.id)}>
        {it.label}
        {#if it.count}<span class="mono">{it.count()}</span>{/if}
      </button>
    {/each}
  </div>
  <div class="foot">
    <BackendStatus />
    <div class="credit">Adel Odeh &middot; <b>AO</b></div>
  </div>
</nav>

<style>
  nav {
    padding: 26px 22px;
    display: flex;
    flex-direction: column;
    gap: 4px;
    border-right: 1px solid var(--hair);
    position: relative;
    width: var(--nav-w);
    min-height: 0;
  }
  .brand {
    font-size: 19px;
    margin-bottom: 34px;
    line-height: 1;
    margin-top: 8px;
  }
  .brand i {
    display: inline-block;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--red);
    margin-left: 3px;
    vertical-align: top;
  }
  .links {
    display: flex;
    flex-direction: column;
  }
  .links button {
    font-size: 14px;
    color: var(--t3);
    padding: 9px 0;
    display: flex;
    justify-content: space-between;
    text-align: left;
  }
  .links button:hover {
    color: var(--t2);
  }
  .links button.on {
    color: var(--t1);
  }
  .links span {
    font-size: 11px;
  }
  .foot {
    margin-top: auto;
    font-size: 11px;
    color: var(--t3);
    line-height: 1.7;
  }
  .credit {
    margin-top: 18px;
  }
  .credit b {
    color: var(--t2);
    font-weight: 500;
  }
</style>
