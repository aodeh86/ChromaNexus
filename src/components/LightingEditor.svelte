<script lang="ts">
  import { onDestroy } from 'svelte';
  import { toHex } from '../lib/color';
  import { LOOK_TYPES, hardwareCapable, keyboardAnimates, lookKey, paramsFromRef, resolveColors, sameEffect, targetLabel, toggleTarget, type EffectParams } from '../lib/effects';
  import { REACTIVE_NOTE, sceneCategory, type SceneMeta } from '../lib/scenes';
  import { devicesStore } from '../lib/stores/devices.svelte';
  import { effectsStore as fx } from '../lib/stores/effects.svelte';
  import { profilesStore as store } from '../lib/stores/profiles.svelte';
  import { ui } from '../lib/stores/ui.svelte';
  import BrightnessSlider from './BrightnessSlider.svelte';
  import ColorRing from './ColorRing.svelte';
  import EffectChips from './EffectChips.svelte';
  import ModeSegment from './ModeSegment.svelte';
  import PresetDots from './PresetDots.svelte';
  import SidePanel from './SidePanel.svelte';
  import Toggle from './Toggle.svelte';

  const STATIC_NOTE = "This scene has no matching keyboard animation, so the keyboard follows its main color (static).";
  const ANIMATED_NOTE = 'Plays a matching built-in keyboard animation.';
  let slot = $state(0);
  let picking = $state(false);
  let advanced = $state(false);
  let naming = $state(false);
  let saveName = $state('');

  const active = $derived(fx.active);
  const info = $derived(active ? fx.info(active.id) : undefined);
  const params = $derived(info && active ? paramsFromRef(info, active.params) : null);
  const colors = $derived(info && params ? resolveColors(info, params.colors) : []);
  const key = $derived(info && params ? lookKey(info.id, params.colors) : null);
  const solid = $derived(key === 'solid');
  const shownColors = $derived(solid ? colors.slice(0, 1) : colors);
  const slotIdx = $derived(Math.min(slot, Math.max(0, shownColors.length - 1)));
  const slotColor = $derived(shownColors[slotIdx]);
  const kbNote = $derived(info && keyboardAnimates(info.id, colors) ? ANIMATED_NOTE : STATIC_NOTE);
  const hw = $derived(info && params ? hardwareCapable(info, devicesStore.devices, params.targets) : []);
  const allIds = $derived(devicesStore.devices.map((d) => d.id));
  const chooseDevices = $derived(params?.targets != null);
  const liveBuiltin = $derived(store.active?.startsWith('builtin:') ? store.active.slice(8) : null);
  const liveScene = $derived(liveBuiltin ? ((fx.builtin as SceneMeta[]).find((b) => b.name === liveBuiltin) ?? null) : null);
  const liveUser = $derived(store.active && !store.active.startsWith('builtin:') && active ? store.active : null);
  const savedLive = $derived(liveUser ? fx.sceneEffects[liveUser] : null);
  const changed = $derived(!!liveUser && !!active && !sameEffect(active, savedLive ?? null));
  const dupe = $derived(saveName.trim() !== '' && store.exists(saveName));
  const reactive = $derived((liveScene ? sceneCategory(liveScene) === 'reactive' : false) || (info as { category?: string } | undefined)?.category === 'reactive');
  const title = $derived(liveScene ? liveScene.name : liveUser ? liveUser : info ? (solid ? 'Solid color' : info.name) : 'Pick a look');
  const blurb = $derived(liveScene ? liveScene.description : liveUser && info ? `${info.name} effect` : info ? info.description : '');

  $effect(() => {
    ui.accentOverride = colors[0] ?? null;
  });
  onDestroy(() => (ui.accentOverride = null));

  /** Every control writes through here: applied to the running effect right away. */
  function live(p: Partial<EffectParams>): void {
    if (!params) return;
    fx.tune({ ...params, ...p });
  }

  function setColor(c: { r: number; g: number; b: number }): void {
    if (!info || !params) return;
    const next = resolveColors(info, params.colors).map((x) => ({ ...x }));
    if (solid) {
      next[0] = { ...c };
      next[1] = { ...c };
    } else next[slotIdx] = { ...c };
    live({ colors: next });
  }

  async function pickType(k: string): Promise<void> {
    const t = LOOK_TYPES.find((x) => x.key === k);
    if (!t) return;
    slot = 0;
    await fx.switchType(t);
  }

  async function saveAs(): Promise<void> {
    const n = saveName.trim();
    if (!n) return;
    fx.flushTune();
    if (await store.saveCurrent(n)) {
      await fx.refreshSceneEffects();
      ui.toast(dupe ? `Scene "${n}" updated` : `Saved "${n}"`);
      saveName = '';
      naming = false;
    }
  }

  async function saveChanges(): Promise<void> {
    if (!liveUser) return;
    fx.flushTune();
    if (await store.saveCurrent(liveUser)) {
      await fx.refreshSceneEffects();
      ui.toast(`"${liveUser}" updated`);
    }
  }

  function cancelSave(): void {
    naming = false;
    saveName = '';
  }

  const fpsModes = [
    { index: 15, name: '15 fps' },
    { index: 30, name: '30 fps' }
  ];
  const scopeModes = [
    { index: 0, name: 'All devices' },
    { index: 1, name: 'Choose' }
  ];
</script>

<SidePanel>
  <div class="head">
    <div class="k">{active ? 'Live now' : 'Nothing running'}</div>
    <div class="nm dots">{title.toUpperCase()}</div>
    {#if blurb}<div class="sub bl">{blurb}</div>{/if}
    {#if reactive}<div class="note">{REACTIVE_NOTE}</div>{/if}
  </div>

  <section aria-label="Animation">
    <div class="k lab">Animation</div>
    <EffectChips types={LOOK_TYPES} catalog={fx.catalog} current={key} onpick={pickType} />
  </section>

  {#if info && params}
    {#if slotColor}
      <section aria-label="Colors">
        <div class="k lab">Colors</div>
        <div class="cols" role="group" aria-label="Effect colors">
          {#each shownColors as c, i (i)}
            <button
              type="button"
              class="dot"
              class:on={slotIdx === i}
              style:background={toHex(c)}
              title={info.color_labels[i] ?? `Color ${i + 1}`}
              aria-label={info.color_labels[i] ?? `Color ${i + 1}`}
              aria-pressed={slotIdx === i && picking}
              onclick={() => {
                picking = slotIdx === i ? !picking : true;
                slot = i;
              }}
            ></button>
          {/each}
        </div>
        {#if picking}
          <div class="pop">
            <ColorRing value={slotColor} onchange={setColor} size={170} />
            <PresetDots value={slotColor} onpick={setColor} />
          </div>
        {/if}
      </section>
    {/if}

    {#if info.animated}
      <BrightnessSlider label="Speed" value={params.speed} onchange={(v) => live({ speed: v })} oncommit={() => fx.flushTune()} />
    {/if}
    <BrightnessSlider value={params.brightness} onchange={(v) => live({ brightness: v })} oncommit={() => fx.flushTune()} />

    <div class="advwrap">
      <button type="button" class="adv" aria-expanded={advanced} onclick={() => (advanced = !advanced)}>
        <span>Advanced &middot; devices, hardware mode, fps</span><span class="chev" class:open={advanced}>&rsaquo;</span>
      </button>
      {#if advanced}
        <div class="grp">
          <div class="k">Devices</div>
          <ModeSegment modes={scopeModes} active={chooseDevices ? 1 : 0} onselect={(i) => live({ targets: i === 1 ? [...allIds] : null })} />
          {#if chooseDevices}
            <div class="chips" role="group" aria-label="Devices">
              {#each devicesStore.devices as d (d.id)}
                {@const noFx = d.backend === 'nzxt'}
                {@const on = !noFx && (params.targets?.includes(d.id) ?? false)}
                <button type="button" class="chip" class:on class:off={noFx} disabled={noFx} aria-pressed={on} title={noFx ? kbNote : undefined} onclick={() => live({ targets: toggleTarget(params.targets ?? [], d.id) })}>{d.name}</button>
              {/each}
            </div>
            {#if devicesStore.devices.some((d) => d.backend === 'nzxt')}
              <div class="sub">{kbNote}</div>
            {/if}
          {/if}
          <div class="sub">{targetLabel(params.targets, devicesStore.count)}</div>
          {#if hw.length > 0}
            <div class="row">
              <div>
                <div class="t">Use hardware mode (zero CPU)</div>
                <div class="sub">{hw.length} {hw.length === 1 ? 'device has' : 'devices have'} a matching mode and run it themselves.</div>
              </div>
              <Toggle label="Use hardware mode" checked={params.hardware} onchange={(v) => live({ hardware: v })} />
            </div>
          {/if}
          {#if info.animated && !params.hardware}
            <div class="k">Frame rate</div>
            <ModeSegment modes={fpsModes} active={params.fps} onselect={(f) => live({ fps: f })} />
          {/if}
        </div>
      {/if}
    </div>
  {:else}
    <p class="sub">Pick a scene on the left, or choose an animation to start. Everything you change applies as you drag.</p>
  {/if}

  <div class="save">
    {#if naming}
      <form
        class="saveas"
        onsubmit={(e) => {
          e.preventDefault();
          saveAs();
        }}
      >
        <!-- svelte-ignore a11y_autofocus -->
        <input class="field" autofocus placeholder={liveBuiltin ? `Name your copy of ${liveBuiltin}` : 'Scene name'} maxlength="48" bind:value={saveName} aria-label="Scene name" />
        <button type="submit" class="btn pri" disabled={!saveName.trim() || !active}>{dupe ? 'Replace' : 'Save'}</button>
      </form>
    {/if}
    {#if liveUser}<button type="button" class="btn" disabled={!changed} onclick={saveChanges}>Save changes</button>{/if}
    {#if naming}
      <button type="button" class="btn" onclick={cancelSave}>Cancel</button>
    {:else}
      <button type="button" class="btn pri" disabled={!active} onclick={() => (naming = true)}>Save as my scene</button>
    {/if}
  </div>
</SidePanel>

<style>
  .head {
    display: flex;
    flex-direction: column;
  }
  .nm {
    font-size: 26px;
    line-height: 1.1;
    margin-top: 6px;
    overflow-wrap: anywhere;
  }
  .bl {
    margin-top: 4px;
  }
  .note {
    margin-top: 10px;
    font-size: 12px;
    color: var(--t2);
    padding: 9px 11px;
    border-radius: var(--r-md);
    background: var(--fill-2);
    border: 1px solid var(--hair);
    line-height: 1.45;
  }
  .lab {
    margin-bottom: 8px;
  }
  .cols {
    display: flex;
    gap: 10px;
    flex-wrap: wrap;
  }
  .dot {
    width: 34px;
    height: 34px;
    border-radius: 50%;
    box-shadow: inset 0 0 0 1px #ffffff33;
  }
  .dot.on {
    box-shadow:
      0 0 0 2px var(--bg),
      0 0 0 3.5px var(--t1);
  }
  .pop {
    margin-top: 14px;
    padding: 14px;
    border-radius: var(--r-lg);
    background: var(--s1);
    border: 1px solid var(--hair2);
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 14px;
  }
  .adv {
    width: 100%;
    font-size: 13px;
    color: var(--t2);
    display: flex;
    justify-content: space-between;
    padding: 12px 0;
    border-top: 1px solid var(--hair);
    text-align: left;
  }
  .chev {
    transition: transform 0.2s;
  }
  .chev.open {
    transform: rotate(90deg);
  }
  .grp {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding-bottom: 6px;
  }
  .chips {
    display: flex;
    gap: 6px;
    flex-wrap: wrap;
  }
  .chip {
    font-size: 12px;
    padding: 6px 10px;
    border-radius: 999px;
    border: 1px solid var(--hair);
    color: var(--t2);
  }
  .chip.on {
    border-color: var(--t1);
    color: var(--t1);
  }
  .chip.off {
    opacity: 0.5;
    cursor: not-allowed;
  }
  .row {
    display: flex;
    justify-content: space-between;
    align-items: flex-start;
    gap: 16px;
  }
  .t {
    font-size: 14px;
    font-weight: 500;
    margin-bottom: 4px;
  }
  .save {
    margin-top: auto;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .saveas {
    display: flex;
    gap: 8px;
  }
  .saveas .field {
    flex: 1;
    min-width: 0;
  }
  .btn {
    width: 100%;
    justify-content: center;
    padding: 12px;
    border-radius: var(--r-md);
    font-weight: 600;
    font-size: 14px;
  }
  .saveas .btn {
    width: auto;
  }
  .btn.pri {
    background: var(--t1);
    color: #000;
  }
  .btn.pri:disabled {
    opacity: 0.4;
  }
</style>
