<script lang="ts">
  interface Props {
    value: number;
    onchange: (v: number) => void;
    oncommit?: () => void;
    label?: string;
    min?: number;
    max?: number;
    unit?: string;
  }
  let { value, onchange, oncommit, label = 'Brightness', min = 0, max = 100, unit = '' }: Props = $props();

  let el: HTMLDivElement | undefined = $state();
  let dragging = $state(false);

  const pct = $derived(max === min ? 0 : ((value - min) / (max - min)) * 100);

  function fromEvent(e: PointerEvent): void {
    if (!el) return;
    const r = el.getBoundingClientRect();
    const t = Math.min(1, Math.max(0, (e.clientX - r.left) / r.width));
    const v = Math.round(min + t * (max - min));
    if (v !== value) onchange(v);
  }

  function down(e: PointerEvent): void {
    if (e.button !== 0) return;
    dragging = true;
    el?.setPointerCapture(e.pointerId);
    fromEvent(e);
  }
  function move(e: PointerEvent): void {
    if (dragging) fromEvent(e);
  }
  function up(): void {
    if (!dragging) return;
    dragging = false;
    oncommit?.();
  }
  function key(e: KeyboardEvent): void {
    const step = e.shiftKey ? 10 : 1;
    let v = value;
    if (e.key === 'ArrowRight' || e.key === 'ArrowUp') v += step;
    else if (e.key === 'ArrowLeft' || e.key === 'ArrowDown') v -= step;
    else if (e.key === 'Home') v = min;
    else if (e.key === 'End') v = max;
    else return;
    e.preventDefault();
    onchange(Math.min(max, Math.max(min, v)));
    oncommit?.();
  }
</script>

<div
  class="slider"
  class:drag={dragging}
  bind:this={el}
  role="slider"
  tabindex="0"
  aria-label={label}
  aria-valuemin={min}
  aria-valuemax={max}
  aria-valuenow={value}
  onpointerdown={down}
  onpointermove={move}
  onpointerup={up}
  onpointercancel={up}
  onkeydown={key}
>
  <b style:width="{pct}%"></b>
  <span>{label}</span>
  <em>{value}{unit}</em>
</div>

<style>
  .slider {
    height: 52px;
    border-radius: var(--r-lg);
    background: var(--fill-3);
    position: relative;
    overflow: hidden;
    cursor: ew-resize;
    touch-action: none;
    outline-offset: 3px;
  }
  b {
    position: absolute;
    inset: 0 auto 0 0;
    background: linear-gradient(90deg, #ffffff10, #ffffff2e);
    border-right: 1px solid #ffffff2e;
    transition: width 0.12s linear;
  }
  .drag b {
    transition: none;
  }
  span {
    position: absolute;
    left: 16px;
    top: 50%;
    transform: translateY(-50%);
    font-size: 13px;
    color: var(--t2);
    pointer-events: none;
  }
  em {
    position: absolute;
    right: 16px;
    top: 50%;
    transform: translateY(-50%);
    font-style: normal;
    font-family: var(--font-dots);
    font-weight: 900;
    font-size: 22px;
    pointer-events: none;
  }
</style>
