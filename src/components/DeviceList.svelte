<script lang="ts">
  import { conflictsStore } from '../lib/stores/conflicts.svelte';
  import { devicesStore as store } from '../lib/stores/devices.svelte';
  import { statusStore } from '../lib/stores/status.svelte';
  import DeviceRow from './DeviceRow.svelte';
  import OpenRgbSetupGuide from './OpenRgbSetupGuide.svelte';

  interface Props {
    /** When set, rows act as multi-select check rows (Sync). */
    checked?: Set<string>;
    ontoggleCheck?: (id: string) => void;
  }
  let { checked, ontoggleCheck }: Props = $props();
</script>

<div class="list">
  {#each store.devices as d (d.id)}
    <DeviceRow
      device={d}
      paused={conflictsStore.pausedLabel(d.id)}
      strip={store.strip(d)}
      on={store.isOn(d)}
      selected={checked ? checked.has(d.id) : store.selectedId === d.id}
      checkable={!!checked}
      checked={checked?.has(d.id) ?? false}
      onselect={() => (checked ? ontoggleCheck?.(d.id) : store.select(d.id))}
      ontoggle={checked ? undefined : () => store.toggle(d.id)}
    />
  {:else}
    {#if store.loaded && !statusStore.needsOpenRgbSetup}
      <div class="empty card">
          <div class="t">No devices found</div>
          <p class="sub">Connect a lighting device, make sure OpenRGB or Dynamic Lighting is running, then rescan.</p>
          <button type="button" class="btn" onclick={() => store.rescan()}>Rescan</button>
      </div>
    {/if}
  {/each}
  {#if store.loaded && statusStore.needsOpenRgbSetup && !checked}
    <div class="guide"><OpenRgbSetupGuide /></div>
  {/if}
</div>

<style>
  .list {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .guide {
    margin-top: 10px;
  }
  .empty {
    padding: 26px 28px;
    display: flex;
    flex-direction: column;
    gap: 10px;
    align-items: flex-start;
    max-width: 520px;
  }
  .t {
    font-size: 18px;
    font-weight: 500;
  }
</style>
