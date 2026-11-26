<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import { api } from '../lib/backend-ref';
  import { createCoalescer } from '../lib/coalesce';
  import { devicesStore } from '../lib/stores/devices.svelte';
  import { ui } from '../lib/stores/ui.svelte';
  import type { Color, Device, Zone } from '../lib/types.gen';
  import { blockCount, blockPattern, clamp, isHubZone, MAX_FANS, partialHint, presetTotal, resizeBlanking, WIZARD_PRESETS } from '../lib/wizard';

  interface Props {
    device: Device;
    zone: Zone;
    onclose: () => void;
  }
  let { device, zone, onclose }: Props = $props();

  /* svelte-ignore state_referenced_locally */
  const range: [number, number] = zone.resizable ?? [1, 1];
  const accent = (): Color => devicesStore.accent ?? { r: 123, g: 92, b: 255 };

  // Captured once: the color to restore when the wizard closes.
  /* svelte-ignore state_referenced_locally */
  const previous = devicesStore.colorOf(device.id, zone.id);
  /* svelte-ignore state_referenced_locally */
  const startCount = zone.leds.length;

  let step = $state(1);
  /* svelte-ignore state_referenced_locally */
  let count = $state(clamp(zone.leds.length || 12, range[0], range[1]));
  let perFan = $state(12);
  let fans = $state(1);
  let busy = $state(false);
  /** LED count the device has right now (the size to blank before shrinking). */
  let current = startCount;

  const hint = $derived(partialHint(count, range, isHubZone(zone)));
  const blocks = $derived(blockCount(count, perFan));
  const sliderPct = $derived(range[1] > range[0] ? ((count - range[0]) / (range[1] - range[0])) * 100 : 0);
  const dots = $derived(blockPattern(Math.min(count, 120), perFan, accent()));

  // Resize at most 5 times per second; the last value always wins.
  const co = createCoalescer({ intervalMs: 200, onError: (e) => ui.error(e) });
  let chain: Promise<unknown> = Promise.resolve();

  function push(): void {
    co.submit('resize', () => {
      const n = count;
      const block = perFan;
      const run = async () => {
        busy = true;
        try {
          const updated = await resizeBlanking(api(), device.id, zone.id, current, n);
          devicesStore.replaceDevice(updated);
          const len = updated.zones.find((x) => x.id === zone.id)?.leds.length ?? n;
          current = len;
          await api().setLedColors(device.id, zone.id, blockPattern(len, block, accent()));
        } finally {
          busy = false;
        }
      };
      chain = chain.then(run, run);
      return chain;
    });
  }

  function setCount(n: number): void {
    const v = clamp(n, range[0], range[1]);
    if (v === count) return;
    count = v;
    push();
  }

  function setPerFan(v: number): void {
    perFan = v;
    count = presetTotal(perFan, fans, range);
    push();
  }

  function setFans(v: number): void {
    fans = v;
    count = presetTotal(perFan, fans, range);
    push();
  }

  function start(): void {
    step = 2;
    push();
    co.flush();
  }

  async function restore(): Promise<void> {
    co.flush();
    await chain.catch(() => {});
    devicesStore.setColor(device.id, previous, zone.id);
    devicesStore.commitColor(device.id, zone.id);
  }

  async function finish(): Promise<void> {
    await restore();
    ui.toast(`${zone.name} set to ${count} LEDs`);
    onclose();
  }

  async function cancel(): Promise<void> {
    if (step > 1) await restore();
    onclose();
  }

  function onkey(e: KeyboardEvent): void {
    if (e.key === 'Escape') void cancel();
  }

  onMount(() => window.addEventListener('keydown', onkey));
  onDestroy(() => {
    window.removeEventListener('keydown', onkey);
    co.dispose();
  });
</script>

<div class="scrim" role="presentation" onclick={() => cancel()}>
  <div class="modal" role="dialog" aria-modal="true" aria-label="Set up LEDs" tabindex="-1" onclick={(e) => e.stopPropagation()} onkeydown={() => {}}>
    <div class="top">
      <div class="k">Set up LEDs &middot; Step {step} of 3</div>
      <button type="button" class="btn ghost sm" onclick={() => cancel()} aria-label="Close">Close</button>
    </div>
    <div class="zone">{device.name} &middot; {zone.name}</div>

    {#if step === 1}
      <h2 class="dots">COUNT<br />THE LEDS</h2>
      <p class="lead">
        This channel can drive a different number of LEDs depending on what is plugged in, and the hardware cannot report it.
        Tell Chroma Nexus how many there are so colors and effects line up.
      </p>
      <ol class="how">
        <li>Choose a count. Your device lights up in alternating white and colored blocks.</li>
        <li>Pick the preset that matches each fan, or adjust until one fan equals one block.</li>
        <li>The last LED is red. When the red LED sits at the very end of your strip, the count is right.</li>
      </ol>
      <div class="foot">
        <button type="button" class="btn" onclick={() => cancel()}>Cancel</button>
        <button type="button" class="btn primary" onclick={start}>Start</button>
      </div>
    {:else if step === 2}
      <div class="big">
        <button type="button" class="step" aria-label="Fewer LEDs" disabled={count <= range[0]} onclick={() => setCount(count - 1)}>&minus;</button>
        <div class="num">
          <span class="dots n">{count}</span>
          <span class="k">LEDs{#if busy}&nbsp;&middot; applying{/if}</span>
        </div>
        <button type="button" class="step" aria-label="More LEDs" disabled={count >= range[1]} onclick={() => setCount(count + 1)}>+</button>
      </div>

      <input
        class="range"
        type="range"
        min={range[0]}
        max={range[1]}
        step="1"
        value={count}
        aria-label="LED count"
        style:--p="{sliderPct}%"
        oninput={(e) => setCount(Number(e.currentTarget.value))}
      />
      <div class="rl mono"><span>{range[0]}</span><span>{range[1]}</span></div>
      {#if hint}<p class="hint" role="note">{hint}</p>{/if}

      <div class="grp">
        <div class="k">LEDs per fan</div>
        <div class="chips">
          {#each WIZARD_PRESETS as p (p)}
            <button type="button" class="chip" class:on={perFan === p} onclick={() => setPerFan(p)}>{p}</button>
          {/each}
        </div>
      </div>
      <div class="grp">
        <div class="k">Fans</div>
        <div class="chips">
          {#each { length: MAX_FANS } as _, i (i)}
            <button type="button" class="chip" class:on={fans === i + 1} onclick={() => setFans(i + 1)}>{i + 1}</button>
          {/each}
        </div>
      </div>

      <div class="preview" aria-hidden="true">
        {#each dots as c, i (i)}
          <u style:background="rgb({c.r} {c.g} {c.b})"></u>
        {/each}
      </div>
      <p class="sub">{blocks} {blocks === 1 ? 'block' : 'blocks'} of {perFan}. Each fan should light as one block, with the red LED last.</p>

      <div class="foot">
        <button type="button" class="btn" onclick={() => (step = 1)}>Back</button>
        <button
          type="button"
          class="btn primary"
          onclick={() => {
            co.flush();
            step = 3;
          }}>Next</button
        >
      </div>
    {:else}
      <h2 class="dots">{count}<br />LEDS</h2>
      <p class="lead">
        {zone.name} will be set to <b>{count} LEDs</b>. Your previous color comes back when you confirm.
      </p>
      <div class="foot">
        <button type="button" class="btn" onclick={() => (step = 2)}>Back</button>
        <button type="button" class="btn primary" onclick={finish}>Confirm</button>
      </div>
    {/if}
    {#if step > 1 && startCount !== count}<p class="sub fine">Closing early keeps the new LED count and restores your color.</p>{/if}
  </div>
</div>

<style>
  .hint {
    margin: -6px 0 0;
    padding: 9px 12px;
    border-radius: var(--r-md, 10px);
    background: var(--fill-1);
    border: 1px solid var(--hair2);
    font-size: 12px;
    line-height: 1.45;
    color: var(--t2);
  }
  .scrim {
    position: fixed;
    inset: 0;
    z-index: 60;
    background: #000000aa;
    backdrop-filter: blur(6px);
    display: grid;
    place-items: center;
  }
  .modal {
    width: 520px;
    max-width: calc(100% - 40px);
    max-height: calc(100% - 40px);
    overflow-y: auto;
    padding: 28px 32px 26px;
    border-radius: var(--r-xl);
    background: var(--s1);
    border: 1px solid var(--hair2);
    box-shadow: 0 40px 120px #000;
    display: flex;
    flex-direction: column;
    gap: 16px;
    position: relative;
  }
  .top {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  .zone {
    font-size: 12px;
    color: var(--t3);
    margin-top: -10px;
  }
  h2 {
    font-size: 44px;
    line-height: 0.95;
    font-weight: 900;
  }
  .lead {
    font-size: 14px;
    line-height: 1.6;
    color: var(--t2);
  }
  .lead b {
    color: var(--t1);
    font-weight: 500;
  }
  .how {
    padding-left: 20px;
    font-size: 13px;
    line-height: 1.7;
    color: var(--t2);
  }
  .foot {
    display: flex;
    justify-content: flex-end;
    gap: 10px;
    margin-top: 6px;
  }
  .big {
    display: grid;
    grid-template-columns: 56px 1fr 56px;
    align-items: center;
    gap: 10px;
  }
  .num {
    text-align: center;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .n {
    font-size: 84px;
    line-height: 1;
    font-variant-numeric: tabular-nums;
  }
  .step {
    width: 56px;
    height: 56px;
    border-radius: 50%;
    background: var(--fill-2);
    border: 1px solid var(--hair2);
    font-size: 24px;
    transition: background 0.15s;
  }
  .step:hover:not(:disabled) {
    background: var(--fill-4);
  }
  .step:disabled {
    opacity: 0.35;
  }
  .range {
    appearance: none;
    -webkit-appearance: none;
    width: 100%;
    height: 8px;
    border-radius: 4px;
    background: linear-gradient(90deg, var(--t1) var(--p), var(--fill-4) var(--p));
    outline: none;
    cursor: pointer;
  }
  .range::-webkit-slider-thumb {
    -webkit-appearance: none;
    width: 22px;
    height: 22px;
    border-radius: 50%;
    background: var(--c);
    border: 3px solid #fff;
    box-shadow: 0 2px 10px #000;
  }
  .rl {
    display: flex;
    justify-content: space-between;
    font-size: 10px;
    color: var(--t3);
    margin-top: -8px;
  }
  .grp {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .chips {
    display: flex;
    gap: 6px;
  }
  .chip {
    flex: 1;
    height: 36px;
    border-radius: var(--r-md);
    background: var(--fill-2);
    border: 1px solid var(--hair);
    font-size: 13px;
    color: var(--t2);
    transition:
      background 0.15s,
      color 0.15s;
  }
  .chip:hover {
    background: var(--fill-4);
  }
  .chip.on {
    background: var(--t1);
    color: var(--bg);
    border-color: transparent;
    font-weight: 500;
  }
  .preview {
    display: flex;
    flex-wrap: wrap;
    gap: 3px;
    padding: 12px 14px;
    border-radius: var(--r-md);
    background: var(--fill-1);
    border: 1px solid var(--hair);
    min-height: 40px;
  }
  .preview u {
    width: 6px;
    height: 6px;
    border-radius: 50%;
  }
  .fine {
    margin-top: -6px;
  }
</style>
