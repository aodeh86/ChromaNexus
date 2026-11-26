<script lang="ts">
  import { onMount } from 'svelte';
  import DevicesView from './components/DevicesView.svelte';
  import LightingView from './components/LightingView.svelte';
  import SettingsView from './components/SettingsView.svelte';
  import SetupWizard from './components/SetupWizard.svelte';
  import Shell from './components/Shell.svelte';
  import SyncView from './components/SyncView.svelte';
  import { effectsStore } from './lib/stores/effects.svelte';
  import { loadBackend } from './lib/backend';
  import { setApi } from './lib/backend-ref';
  import { toHex } from './lib/color';
  import { conflictsStore } from './lib/stores/conflicts.svelte';
  import { devicesStore } from './lib/stores/devices.svelte';
  import type { Deps, Unlisten } from './lib/stores/deps';
  import { profilesStore } from './lib/stores/profiles.svelte';
  import { settingsStore } from './lib/stores/settings.svelte';
  import { setupStore } from './lib/stores/setup.svelte';
  import { statusStore } from './lib/stores/status.svelte';
  import { ui } from './lib/stores/ui.svelte';
  import { updatesStore } from './lib/stores/updates.svelte';

  let ready = $state(false);

  // The user's current light color is the only accent in the whole UI.
  const accent = $derived(toHex(ui.accentOverride ?? devicesStore.accent ?? settingsStore.value?.skin_color ?? { r: 123, g: 92, b: 255 }));
  $effect(() => {
    document.documentElement.style.setProperty('--c', accent);
  });

  onMount(() => {
    const offs: Unlisten[] = [];
    let dead = false;
    (async () => {
      const b = await loadBackend();
      setApi(b.api);
      ui.mock = b.mock;
      const deps: Deps = { api: b.api, events: b.events, onError: (e) => ui.error(e) };
      await settingsStore.init(deps);
      const parts = await Promise.all([
        devicesStore.init(deps),
        statusStore.init(deps),
        conflictsStore.init(deps),
        setupStore.init(deps),
        profilesStore.init(deps, settingsStore.value?.last_profile ?? null),
        effectsStore.init(deps)
      ]);
      parts.push(await updatesStore.init(deps));
      if (dead) parts.forEach((f) => f());
      else {
        offs.push(...parts);
        updatesStore.startAuto(
          () => ({ enabled: settingsStore.value?.auto_update ?? false, last: settingsStore.value?.last_update_check ?? 0 }),
          (nowS) => void settingsStore.update({ last_update_check: nowS })
        );
      }
      ready = true;
    })().catch((e) => ui.error(e));
    return () => {
      dead = true;
      offs.forEach((f) => f());
    };
  });
</script>

<Shell>
  {#if ready}
    {#if ui.route === 'devices'}
      <DevicesView />
    {:else if ui.route === 'lighting'}
      <LightingView />
    {:else if ui.route === 'sync'}
      <SyncView />
    {:else}
      <SettingsView />
    {/if}
  {/if}
</Shell>

{#if ready && setupStore.visible}
  <SetupWizard />
{/if}
