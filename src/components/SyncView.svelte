<script lang="ts">
  import { onDestroy } from 'svelte';
  import { PRESETS } from '../lib/color';
  import { devicesStore as store } from '../lib/stores/devices.svelte';
  import { ui } from '../lib/stores/ui.svelte';
  import type { Color } from '../lib/types.gen';
  import ColorControls from './ColorControls.svelte';
  import DeviceList from './DeviceList.svelte';
  import PageHeader from './PageHeader.svelte';
  import SidePanel from './SidePanel.svelte';

  let color = $state<Color>({ ...PRESETS[0] });
  let brightness = $state(80);
  let checked = $state(new Set<string>());
  let busy = $state(false);

  $effect(() => {
    ui.accentOverride = color;
  });
  onDestroy(() => (ui.accentOverride = null));

  function toggle(id: string): void {
    const next = new Set(checked);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    checked = next;
  }

  const allSelected = $derived(store.count > 0 && checked.size === store.count);

  async function run(ids: string[] | 'all'): Promise<void> {
    busy = true;
    const ok = await store.applyTo(ids, { ...color }, brightness);
    busy = false;
    if (ok) ui.toast(ids === 'all' ? 'Applied to all devices' : `Applied to ${ids.length} ${ids.length === 1 ? 'device' : 'devices'}`);
  }
</script>

<main>
  <PageHeader kicker="One color, many devices" title="SYNC">
    <button
      type="button"
      class="btn"
      onclick={() => (checked = allSelected ? new Set() : new Set(store.devices.map((d) => d.id)))}
    >
      {allSelected ? 'Select none' : 'Select all'}
    </button>
  </PageHeader>
  <DeviceList {checked} ontoggleCheck={toggle} />
</main>

<SidePanel>
  <div>
    <div class="k">Sync color</div>
    <div class="sel">{checked.size === 0 ? 'No devices selected' : `${checked.size} selected`}</div>
    <div class="sub">Pick a color and brightness, then apply.</div>
  </div>
  <ColorControls {color} {brightness} onColor={(c) => (color = c)} onBrightness={(v) => (brightness = v)} />
  <div class="act">
    <button type="button" class="btn primary" disabled={busy || checked.size === 0} onclick={() => run([...checked])}>
      Apply to selected
    </button>
    <button type="button" class="btn" disabled={busy || store.count === 0} onclick={() => run('all')}>Apply to all</button>
  </div>
</SidePanel>

<style>
  main {
    padding: 30px 34px;
    overflow-y: auto;
    min-width: 0;
  }
  main > :global(.hero) {
    padding-right: 70px;
  }
  .sel {
    font-size: 22px;
    font-weight: 500;
    letter-spacing: -0.01em;
    margin-top: 8px;
  }
  .act {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .act .btn {
    height: 40px;
  }
</style>
