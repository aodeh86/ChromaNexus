<script lang="ts">
  import { api } from '../lib/backend-ref';
  import { keyboardAnimates, paramsFromRef, resolveColors } from '../lib/effects';
  import { kindLabel } from '../lib/leds';
  import { ui } from '../lib/stores/ui.svelte';
  import type { Color, Device } from '../lib/types.gen';
  import { devicesStore as store } from '../lib/stores/devices.svelte';
  import { effectsStore as fx } from '../lib/stores/effects.svelte';
  import BrightnessSlider from './BrightnessSlider.svelte';
  import ColorControls from './ColorControls.svelte';
  import ModeSegment from './ModeSegment.svelte';
  import SidePanel from './SidePanel.svelte';
  import Toggle from './Toggle.svelte';
  import ZoneRow from './ZoneRow.svelte';
  import ZoneWizard from './ZoneWizard.svelte';

  let { device }: { device: Device } = $props();

  let zoneSel = $state<number | null>(null);
  let wizardZone = $state<number | null>(null);
  const wizZone = $derived(device.zones.find((z) => z.id === wizardZone) ?? null);

  const st = $derived(store.states[device.id]);
  const color = $derived(store.colorOf(device.id, zoneSel));
  const brightness = $derived(st?.brightness ?? 100);
  const mode = $derived(store.activeMode(device));
  const activeModeObj = $derived(device.modes.find((m) => m.index === mode));
  const showZones = $derived(device.zones.length > 1 || device.zones.some((z) => z.resizable));

  const kbAnimates = $derived.by(() => {
    const a = fx.active;
    const i = a ? fx.info(a.id) : undefined;
    return !!a && !!i && keyboardAnimates(i.id, resolveColors(i, paramsFromRef(i, a.params).colors));
  });

  let compat = $state(false);
  const loadCompat = async (id: string): Promise<void> => {
    try {
      compat = (await api().listCompatDevices()).includes(id);
    } catch {
      compat = false;
    }
  };
  $effect(() => {
    void loadCompat(device.id);
  });
  async function setCompat(on: boolean): Promise<void> {
    compat = on;
    try {
      await api().setCompatStatic(device.id, on);
    } catch (e) {
      compat = !on;
      ui.error(e);
    }
  }

  const setColor = (c: Color) => store.setColor(device.id, c, zoneSel);
</script>

<SidePanel>
  <div>
    <div class="k">{zoneSel === null ? 'Selected' : 'Zone'}</div>
    <div class="sel">{kindLabel(device.kind)}</div>
    <div class="sub">
      {device.name} &middot; {device.zones.length}
      {device.zones.length === 1 ? 'zone' : 'zones'}
    </div>
  </div>

  {#if zoneSel !== null}
    <div class="zhead">
      <span>{device.zones.find((z) => z.id === zoneSel)?.name}</span>
      <button type="button" class="btn ghost sm" onclick={() => (zoneSel = null)}>Whole device</button>
    </div>
  {/if}

  <ColorControls
    {color}
    {brightness}
    onColor={setColor}
    onColorCommit={() => store.commitColor(device.id, zoneSel)}
    onBrightness={(v) => store.setBrightness(device.id, v)}
    onBrightnessCommit={() => store.commitBrightness(device.id)}
  />

  {#if device.modes.length > 0}
    <ModeSegment modes={device.modes} active={mode} onselect={(i) => store.setMode(device.id, i)} />
    {#if activeModeObj?.speed}
      <BrightnessSlider
        label="Speed"
        min={activeModeObj.speed.min}
        max={activeModeObj.speed.max}
        value={st?.mode_params?.speed ?? activeModeObj.speed.value}
        onchange={(v) => store.setSpeed(device.id, v)}
        oncommit={() => store.commitMode(device.id)}
      />
    {/if}
  {/if}

  {#if device.backend === 'nzxt'}
    <div class="sub">
      {#if kbAnimates}
        Plays a matching built-in keyboard animation. It saves to keyboard memory, so it changes only when the scene, its colors or its speed change.
      {:else}
        Effects are not drawn on this device (it saves to keyboard memory). It follows the scene's main color as one static color; scenes with a matching built-in animation play it.
      {/if}
    </div>
  {:else}
    <div class="row">
      <div class="lbl">
        <div class="t">Compatibility mode (single color effects)</div>
        <div class="sub">For devices that stay dark during effects. They get one solid color per frame instead of per-light colors.</div>
      </div>
      <Toggle label="Compatibility mode" checked={compat} onchange={setCompat} />
    </div>
  {/if}

  {#if showZones}
    <div class="zones">
      <div class="k zk">Zones</div>
      {#each device.zones as z (z.id)}
        <ZoneRow
          zone={z}
          color={store.colorOf(device.id, z.id)}
          active={zoneSel === z.id}
          onselect={() => (zoneSel = zoneSel === z.id ? null : z.id)}
          onsetup={() => (wizardZone = z.id)}
        />
      {/each}
    </div>
  {/if}
</SidePanel>

{#if wizZone}
  <ZoneWizard {device} zone={wizZone} onclose={() => (wizardZone = null)} />
{/if}

<style>
  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 14px;
  }
  .t {
    font-size: 13px;
    font-weight: 500;
  }
  .sel {
    font-size: 22px;
    font-weight: 500;
    letter-spacing: -0.01em;
    margin-top: 8px;
  }
  .sub {
    margin-top: 3px;
  }
  .zhead {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin: -14px 0 -8px;
    font-size: 13px;
    color: var(--t2);
  }
  .zones {
    display: flex;
    flex-direction: column;
    gap: 2px;
    margin: 0 -12px;
  }
  .zk {
    padding: 0 12px 8px;
  }
</style>
