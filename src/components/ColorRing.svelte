<script lang="ts">
  import { untrack } from 'svelte';
  import { colorsEqual, hsvToRgb, luma, parseHex, rgbToHsv, toHex, type Hsv } from '../lib/color';
  import type { Color } from '../lib/types.gen';

  interface Props {
    value: Color;
    onchange: (c: Color) => void;
    oncommit?: () => void;
    size?: number;
  }
  let { value, onchange, oncommit, size = 240 }: Props = $props();

  let hsv = $state<Hsv>(untrack(() => rgbToHsv(value)));
  let dragging = $state(false);
  let editing = $state(false);
  let hexText = $state('');
  let ring: HTMLDivElement | undefined = $state();

  const rgb = $derived(hsvToRgb(hsv.h, hsv.s, hsv.v));
  const hex = $derived(toHex(rgb));
  const dark = $derived(luma(rgb) > 0.55);

  // Follow external changes (events, presets, other views) but never fight a drag.
  $effect(() => {
    const v = value;
    if (dragging) return;
    const cur = untrack(() => hsvToRgb(hsv.h, hsv.s, hsv.v));
    if (colorsEqual(cur, v)) return;
    const n = rgbToHsv(v);
    // Keep the hue when the new color has none (gray / black).
    hsv = { h: n.s === 0 || n.v === 0 ? untrack(() => hsv.h) : n.h, s: n.s, v: n.v };
  });

  $effect(() => {
    const h = hex;
    if (!editing) hexText = h;
  });

  const R = 111; // ring mid-radius for a 240 box; scaled below
  const k = $derived(size / 240);
  const hx = $derived(size / 2 + Math.cos((hsv.h * Math.PI) / 180) * R * k);
  const hy = $derived(size / 2 + Math.sin((hsv.h * Math.PI) / 180) * R * k);

  function emit(next: Hsv): void {
    hsv = next;
    onchange(hsvToRgb(next.h, next.s, next.v));
  }

  function hueFrom(e: PointerEvent): void {
    if (!ring) return;
    const r = ring.getBoundingClientRect();
    const dx = e.clientX - (r.left + r.width / 2);
    const dy = e.clientY - (r.top + r.height / 2);
    let deg = (Math.atan2(dy, dx) * 180) / Math.PI;
    if (deg < 0) deg += 360;
    // A gray or black pick would make hue changes invisible: lift it to a visible color.
    emit({ h: deg, s: hsv.s < 0.05 ? 1 : hsv.s, v: hsv.v < 0.05 ? 1 : hsv.v });
  }

  function down(e: PointerEvent): void {
    if (e.button !== 0 || !ring) return;
    const r = ring.getBoundingClientRect();
    const dist = Math.hypot(e.clientX - (r.left + r.width / 2), e.clientY - (r.top + r.height / 2)) / (r.width / 240);
    if (dist < 82 || dist > 128) return;
    dragging = true;
    ring.setPointerCapture(e.pointerId);
    hueFrom(e);
  }
  function move(e: PointerEvent): void {
    if (dragging) hueFrom(e);
  }
  function up(): void {
    if (!dragging) return;
    dragging = false;
    oncommit?.();
  }
  function key(e: KeyboardEvent): void {
    const step = e.shiftKey ? 15 : 3;
    let h = hsv.h;
    if (e.key === 'ArrowRight' || e.key === 'ArrowUp') h += step;
    else if (e.key === 'ArrowLeft' || e.key === 'ArrowDown') h -= step;
    else return;
    e.preventDefault();
    emit({ ...hsv, h: (h + 360) % 360 });
    oncommit?.();
  }

  function commitHex(): void {
    editing = false;
    const c = parseHex(hexText);
    if (!c) {
      hexText = hex;
      return;
    }
    if (!colorsEqual(c, rgb)) {
      emit(rgbToHsv(c).s === 0 ? { ...rgbToHsv(c), h: hsv.h } : rgbToHsv(c));
      oncommit?.();
    }
    hexText = toHex(c);
  }

  function onSat(e: Event): void {
    const s = Number((e.currentTarget as HTMLInputElement).value) / 100;
    emit({ ...hsv, s, v: hsv.v < 0.05 ? 1 : hsv.v });
  }
</script>

<div class="wrap">
  <div
    class="ring"
    bind:this={ring}
    style:width="{size}px"
    style:height="{size}px"
    style:--ring-inset="{18 * k}px"
    style:--cen-inset="{44 * k}px"
    style:--cc={hex}
    role="slider"
    tabindex="0"
    aria-label="Hue"
    aria-valuemin={0}
    aria-valuemax={360}
    aria-valuenow={Math.round(hsv.h)}
    onpointerdown={down}
    onpointermove={move}
    onpointerup={up}
    onpointercancel={up}
    onkeydown={key}
  >
    <div class="h" style:left="{hx - 11}px" style:top="{hy - 11}px" style:background={hex}></div>
    <div class="cen" class:dark>
      <input
        class="hex mono"
        spellcheck="false"
        maxlength="7"
        aria-label="Hex color"
        bind:value={hexText}
        onfocus={() => (editing = true)}
        onblur={commitHex}
        onkeydown={(e) => {
          if (e.key === 'Enter') (e.currentTarget as HTMLInputElement).blur();
          if (e.key === 'Escape') {
            hexText = hex;
            (e.currentTarget as HTMLInputElement).blur();
          }
          e.stopPropagation();
        }}
      />
    </div>
  </div>

  <label class="sat">
    <span class="k">Saturation</span>
    <input
      type="range"
      min="0"
      max="100"
      value={Math.round(hsv.s * 100)}
      style:--hue={toHex(hsvToRgb(hsv.h, 1, Math.max(hsv.v, 0.4)))}
      oninput={onSat}
      onchange={() => oncommit?.()}
    />
  </label>
</div>

<style>
  .wrap {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 22px;
  }
  .ring {
    position: relative;
    border-radius: 50%;
    margin: 4px auto 0;
    touch-action: none;
    background: conic-gradient(
      from 90deg,
      hsl(0 100% 58%),
      hsl(30 100% 55%),
      hsl(60 100% 52%),
      hsl(90 70% 52%),
      hsl(120 65% 50%),
      hsl(150 80% 48%),
      hsl(180 100% 50%),
      hsl(210 100% 55%),
      hsl(240 85% 66%),
      hsl(270 80% 62%),
      hsl(300 80% 60%),
      hsl(330 100% 58%),
      hsl(360 100% 58%)
    );
  }
  .ring::before {
    content: '';
    position: absolute;
    inset: var(--ring-inset);
    border-radius: 50%;
    background: #0d0d0f;
    pointer-events: none;
  }
  .cen {
    position: absolute;
    inset: var(--cen-inset);
    border-radius: 50%;
    background: var(--cc);
    box-shadow:
      0 0 60px var(--cc),
      inset 0 0 0 1px #ffffff30;
    display: grid;
    place-items: center;
    transition: background-color 0.12s linear;
  }
  .hex {
    width: 96px;
    text-align: center;
    background: transparent;
    border: 0;
    outline: none;
    font-size: 12px;
    color: #fffc;
    letter-spacing: 0.04em;
    cursor: text;
    mix-blend-mode: normal;
  }
  .cen.dark .hex {
    color: #000b;
  }
  .hex:focus {
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  .h {
    position: absolute;
    width: 22px;
    height: 22px;
    border-radius: 50%;
    border: 3px solid #fff;
    box-shadow: 0 2px 10px #000;
    z-index: 1;
    pointer-events: none;
  }
  .sat {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 14px;
  }
  .sat .k {
    font-size: 10px;
    flex: none;
    width: 70px;
  }
  .sat input {
    flex: 1;
    appearance: none;
    height: 6px;
    border-radius: 3px;
    background: linear-gradient(90deg, #ffffff, var(--hue));
    outline-offset: 4px;
  }
  .sat input::-webkit-slider-thumb {
    appearance: none;
    width: 16px;
    height: 16px;
    border-radius: 50%;
    background: var(--t1);
    box-shadow: 0 1px 6px #000;
    border: 0;
  }
</style>
