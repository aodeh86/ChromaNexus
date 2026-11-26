<script lang="ts">
  import { onMount } from 'svelte';
  import { renderEffect, resolveColors, speedMul, type EffectInfo } from '../lib/effects';
  import { previewClock } from '../lib/preview-clock';
  import type { Color } from '../lib/types.gen';

  interface Props {
    info: EffectInfo;
    colors?: Color[];
    speed?: number;
    brightness?: number;
    leds?: number;
    height?: number;
  }
  let { info, colors = [], speed = 50, brightness = 100, leds = 26, height = 26 }: Props = $props();

  let canvas: HTMLCanvasElement | undefined = $state();
  let box: HTMLDivElement | undefined = $state();
  let width = $state(240);
  let last = 0;
  let phase = 0;

  function draw(): void {
    const cv = canvas;
    if (!cv) return;
    const ctx = cv.getContext('2d');
    if (!ctx) return;
    const dpr = Math.min(2, window.devicePixelRatio || 1);
    const w = Math.max(1, Math.round(width * dpr));
    const h = Math.round(height * dpr);
    if (cv.width !== w || cv.height !== h) {
      cv.width = w;
      cv.height = h;
    }
    ctx.clearRect(0, 0, w, h);
    const px = renderEffect(info.id, resolveColors(info, colors), phase, leds);
    const k = Math.min(1, Math.max(0, brightness / 100));
    const step = w / leds;
    const r = Math.min(step * 0.34, h * 0.4);
    for (let i = 0; i < leds; i++) {
      const c = px[i];
      ctx.fillStyle = `rgb(${Math.round(c.r * k)} ${Math.round(c.g * k)} ${Math.round(c.b * k)})`;
      ctx.beginPath();
      ctx.arc(step * (i + 0.5), h / 2, r, 0, Math.PI * 2);
      ctx.fill();
    }
  }

  onMount(() => {
    const ro = new ResizeObserver(() => {
      if (box) width = box.clientWidth;
    });
    if (box) ro.observe(box);
    const off = previewClock().subscribe((now) => {
      // Effect time advances with the speed setting, like the real thing.
      const dt = Math.max(0, now - last);
      last = now;
      phase = dt > 1 ? now * speedMul(speed) : phase + dt * speedMul(speed);
      draw();
    });
    return () => {
      off();
      ro.disconnect();
    };
  });

  // Redraw when the settings change while the clock is paused (hidden, reduced motion).
  $effect(() => {
    void [info.id, colors, brightness, leds, width, speed];
    draw();
  });
</script>

<div class="strip" bind:this={box} style:height="{height}px" aria-hidden="true">
  <canvas bind:this={canvas} style:width="100%" style:height="{height}px"></canvas>
</div>

<style>
  .strip {
    width: 100%;
    min-width: 0;
  }
  canvas {
    display: block;
  }
</style>
