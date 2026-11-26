<script lang="ts">
  import { colorsEqual, PRESETS, toHex } from '../lib/color';
  import type { Color } from '../lib/types.gen';

  interface Props {
    value: Color;
    onpick: (c: Color) => void;
    colors?: Color[];
  }
  let { value, onpick, colors = PRESETS }: Props = $props();
</script>

<div class="pre" role="group" aria-label="Preset colors">
  {#each colors as p (toHex(p))}
    <button
      type="button"
      class:on={colorsEqual(p, value)}
      style:background={toHex(p)}
      aria-label={toHex(p)}
      onclick={() => onpick(p)}
    ></button>
  {/each}
</div>

<style>
  .pre {
    display: flex;
    gap: 10px;
    justify-content: space-between;
  }
  button {
    width: 30px;
    height: 30px;
    border-radius: 50%;
    box-shadow: inset 0 0 0 1px #ffffff26;
    transition: box-shadow 0.15s;
    flex: none;
  }
  button.on {
    box-shadow:
      0 0 0 2px var(--bg),
      0 0 0 3.5px var(--t1);
  }
</style>
