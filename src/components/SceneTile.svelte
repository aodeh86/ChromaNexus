<script lang="ts">
  import type { Snippet } from 'svelte';
  import type { EffectInfo } from '../lib/effects';
  import type { Color } from '../lib/types.gen';
  import EffectPreview from './EffectPreview.svelte';

  interface Props {
    name: string;
    description: string;
    live: boolean;
    info?: EffectInfo;
    colors?: Color[];
    speed?: number;
    brightness?: number;
    onapply: () => void;
    /** Extra badges and the actions menu (user scenes). */
    extra?: Snippet;
    /** Replaces the name button (rename field). */
    title?: Snippet;
  }
  let { name, description, live, info, colors = [], speed = 50, brightness = 100, onapply, extra, title }: Props = $props();
</script>

<div class="tile" class:live>
  <div class="n">
    {#if title}
      {@render title()}
    {:else}
      <button type="button" class="nmbtn dots" aria-pressed={live} onclick={onapply}>{name.toUpperCase()}</button>
    {/if}
    {#if live}<span class="tag">Live</span>{/if}
    {#if extra}{@render extra()}{/if}
  </div>
  <button type="button" class="body" tabindex="-1" aria-hidden="true" onclick={onapply}>
    <span class="d" title={description}>{description}</span>
    {#if info}
      <EffectPreview {info} {colors} {speed} {brightness} leds={26} height={14} />
    {:else}
      <span class="static mono">Static colors</span>
    {/if}
  </button>
</div>

<style>
  .tile {
    border-radius: var(--r-lg);
    background: #ffffff06;
    border: 1px solid var(--hair);
    padding: 14px;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
    transition:
      background 0.2s,
      border-color 0.2s;
  }
  .tile:hover {
    background: #ffffff0b;
  }
  .tile.live {
    border-color: var(--c);
    box-shadow: 0 0 0 1px var(--c) inset;
  }
  .n {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 26px;
  }
  .nmbtn {
    font-size: 15px;
    line-height: 1.2;
    flex: 1;
    min-width: 0;
    text-align: left;
    color: inherit;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .tag {
    font-size: 10px;
    font-weight: 600;
    padding: 2px 7px;
    border-radius: 999px;
    border: 1px solid var(--c);
    color: var(--c);
  }
  .body {
    display: flex;
    flex-direction: column;
    gap: 12px;
    text-align: left;
    width: 100%;
    cursor: pointer;
  }
  .d {
    font-size: 12px;
    color: var(--t3);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .static {
    display: flex;
    align-items: center;
    height: 14px;
    font-size: 10px;
    color: var(--t3);
  }
</style>
