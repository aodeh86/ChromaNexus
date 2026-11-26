<script lang="ts">
  import { toHex } from '../lib/color';
  import type { Color, Zone } from '../lib/types.gen';

  interface Props {
    zone: Zone;
    color: Color;
    active: boolean;
    onselect: () => void;
    /** Opens the LED setup wizard (only offered for resizable zones). */
    onsetup?: () => void;
  }
  let { zone, color, active, onselect, onsetup }: Props = $props();

  const empty = $derived(!!zone.resizable && zone.leds.length === 0);
</script>

<div class="wrap">
  <button type="button" class="zr" class:on={active} onclick={onselect} aria-pressed={active}>
    <span class="sw" style:background={toHex(color)}></span>
    <span class="nm">{zone.name}</span>
    <span class="n mono">{zone.leds.length}</span>
    <span class="hx mono">{toHex(color)}</span>
  </button>
  {#if zone.resizable && onsetup}
    <div class="setup" class:prompt={empty}>
      {#if empty}<span class="hint">No LEDs configured yet</span>{/if}
      <button type="button" class="btn sm" class:primary={empty} onclick={onsetup}>Set up LEDs</button>
    </div>
  {/if}
</div>

<style>
  .zr {
    display: grid;
    grid-template-columns: 18px minmax(0, 1fr) auto 64px;
    align-items: center;
    gap: 12px;
    width: 100%;
    padding: 10px 12px;
    border-radius: var(--r-md);
    border: 1px solid transparent;
    text-align: left;
    font-size: 13px;
    transition:
      background 0.15s,
      border-color 0.15s;
  }
  .zr:hover {
    background: var(--fill-2);
  }
  .zr.on {
    background: var(--fill-2);
    border-color: var(--hair2);
  }
  .sw {
    width: 18px;
    height: 18px;
    border-radius: 50%;
    box-shadow: inset 0 0 0 1px #ffffff26;
  }
  .nm {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .n,
  .hx {
    font-size: 11px;
    color: var(--t3);
  }
  .hx {
    text-align: right;
  }
  .setup {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 10px;
    padding: 2px 12px 8px 42px;
  }
  .setup.prompt {
    margin: 2px 12px 8px;
    padding: 8px 10px 8px 12px;
    border-radius: var(--r-md);
    border: 1px solid color-mix(in srgb, var(--c) 55%, transparent);
    background: color-mix(in srgb, var(--c) 10%, transparent);
    justify-content: space-between;
  }
  .hint {
    font-size: 12px;
    color: var(--t2);
  }
</style>
