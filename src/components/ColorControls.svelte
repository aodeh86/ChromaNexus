<script lang="ts">
  import type { Color } from '../lib/types.gen';
  import BrightnessSlider from './BrightnessSlider.svelte';
  import ColorRing from './ColorRing.svelte';
  import PresetDots from './PresetDots.svelte';

  interface Props {
    color: Color;
    brightness: number;
    onColor: (c: Color) => void;
    onColorCommit?: () => void;
    onBrightness: (v: number) => void;
    onBrightnessCommit?: () => void;
  }
  let { color, brightness, onColor, onColorCommit, onBrightness, onBrightnessCommit }: Props = $props();
</script>

<div class="cc">
  <ColorRing value={color} onchange={onColor} oncommit={onColorCommit} />
  <PresetDots
    value={color}
    onpick={(c) => {
      onColor(c);
      onColorCommit?.();
    }}
  />
  <BrightnessSlider value={brightness} onchange={onBrightness} oncommit={onBrightnessCommit} />
</div>

<style>
  .cc {
    display: flex;
    flex-direction: column;
    gap: 30px;
  }
</style>
