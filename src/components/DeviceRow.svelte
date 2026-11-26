<script lang="ts">
  import { toHex } from '../lib/color';
  import { backendLabel, kindLabel } from '../lib/leds';
  import type { Color, Device } from '../lib/types.gen';
  import Toggle from './Toggle.svelte';

  interface Props {
    device: Device;
    strip: Color[] | null;
    on: boolean;
    selected?: boolean;
    onselect: () => void;
    ontoggle?: () => void;
    /** Sync mode: show a check mark instead of the on/off switch. */
    checkable?: boolean;
    checked?: boolean;
    /** Name of the app (or "Rule") that currently has this device paused. */
    paused?: string | null;
  }
  let { device, strip, on, selected = false, onselect, ontoggle, checkable = false, checked = false, paused = null }: Props = $props();

  const dim = '#26262b';
  // Static shimmer, same as the approved mockup: a soft sine on opacity.
  const shimmer = (i: number): number => 0.35 + 0.65 * Math.abs(Math.sin(i * 0.35));
  const solid = $derived(!!strip && strip.length > 0 && strip.every((c) => c.r === strip[0].r && c.g === strip[0].g && c.b === strip[0].b));
</script>

<div class="row" class:sel={selected} class:off={!on} class:gone={!device.available} class:paused={!!paused}>
  <button type="button" class="hit" aria-pressed={selected} aria-label={device.name} onclick={onselect}></button>

  <div class="id">
    <div class="dn">
      {kindLabel(device.kind)}
      <span class="badge" title={device.also_seen_in.length ? `Also seen in ${device.also_seen_in.join(', ')}` : ''}>
        {backendLabel(device.backend)}
      </span>
      {#if paused}<span class="badge paused" title="Chroma Nexus is not writing to this device">Paused &middot; {paused}</span>{/if}
    </div>
    <div class="dt">
      {device.name} &middot; {device.led_count} LEDs
      {#if !device.available}&middot; <span class="unavail">Unavailable</span>{/if}
    </div>
  </div>

  <div class="leds" aria-hidden="true">
    {#if strip}
      {#each strip as c, i (i)}
        {@const h = toHex(c)}
        <u
          style:background={on && device.available ? h : dim}
          style:opacity={on && device.available ? (solid ? shimmer(i) : 1) : 0.55}
          style:box-shadow={on && device.available && (c.r | c.g | c.b) > 24 ? `0 0 6px ${h}` : 'none'}
        ></u>
      {/each}
    {:else}
      {#each { length: Math.min(device.led_count, 64) } as _, i (i)}
        <u style:background={dim} style:opacity="0.55"></u>
      {/each}
    {/if}
  </div>

  <div class="ctl">
    {#if checkable}
      <span class="check" class:on={checked} aria-hidden="true">
        <svg viewBox="0 0 16 16" width="12" height="12"><path d="M3 8.5l3.2 3L13 4.5" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" /></svg>
      </span>
    {:else if ontoggle}
      <Toggle checked={on} disabled={!device.available} label={`${device.name} power`} onchange={() => ontoggle()} />
    {/if}
  </div>
</div>

<style>
  .row {
    position: relative;
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(120px, 270px) 44px;
    align-items: center;
    gap: 16px;
    padding: 16px 18px;
    border-radius: var(--r-lg);
    background: var(--fill-1);
    border: 1px solid transparent;
    transition:
      background 0.2s,
      border-color 0.2s;
  }
  .row:hover {
    background: #ffffff08;
  }
  .row.sel {
    background: var(--fill-2);
    border-color: var(--hair2);
  }
  .row.gone .id,
  .row.gone .leds {
    opacity: 0.5;
  }
  .hit {
    position: absolute;
    inset: 0;
    border-radius: inherit;
    z-index: 0;
  }
  .id,
  .leds,
  .ctl {
    position: relative;
    z-index: 1;
    pointer-events: none;
  }
  .ctl {
    pointer-events: auto;
    display: flex;
    justify-content: flex-end;
  }
  .dn {
    font-size: 15px;
    font-weight: 500;
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .dt {
    font-size: 12px;
    color: var(--t3);
    margin-top: 3px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .unavail {
    color: var(--t2);
  }
  .badge {
    opacity: 0.8;
  }
  .badge.paused {
    opacity: 1;
    color: var(--t1);
    border-color: var(--hair2);
  }
  .row.paused .leds {
    opacity: 0.45;
  }
  .leds {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
    justify-content: flex-end;
  }
  .leds u {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    transition: background-color 0.15s linear;
  }
  .check {
    width: 24px;
    height: 24px;
    border-radius: 7px;
    border: 1px solid var(--hair2);
    display: grid;
    place-items: center;
    color: transparent;
    transition:
      background 0.15s,
      color 0.15s;
  }
  .check.on {
    background: var(--t1);
    color: var(--bg);
    border-color: transparent;
  }
</style>
