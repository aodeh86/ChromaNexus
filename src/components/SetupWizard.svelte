<script lang="ts">
  import { PRESETS, toHex } from '../lib/color';
  import { shortAppName } from '../lib/conflicts';
  import { openExternal } from '../lib/platform';
  import { channelLabel, hasStaticMode, STEPS, testable } from '../lib/setup';
  import { setupStore as s } from '../lib/stores/setup.svelte';
  import { ui } from '../lib/stores/ui.svelte';
  import type { Device, Zone } from '../lib/types.gen';
  import PawnioCard from './PawnioCard.svelte';
  import PresetDots from './PresetDots.svelte';
  import Toasts from './Toasts.svelte';
  import Toggle from './Toggle.svelte';
  import WindowControls from './WindowControls.svelte';
  import ZoneWizard from './ZoneWizard.svelte';

  let zoneFix = $state<{ device: Device; zone: Zone } | null>(null);

  const id = $derived(STEPS[s.step].id);
  const fixZone = $derived(s.fixDevice?.zones[s.fixIndex] ?? null);

  const leds = (d: Device) => Array.from({ length: Math.min(12, d.led_count) });

  async function finish(toScenes: boolean): Promise<void> {
    if (await s.finish()) {
      ui.toast('Setup complete');
      if (toScenes) ui.go('lighting');
    }
  }
</script>

<div class="wiz" role="dialog" aria-label="Chroma Nexus setup">
  <div class="amb" aria-hidden="true"></div>
  <div class="drag" data-tauri-drag-region></div>
  <aside>
    <div class="brand dots">CHROMA<br />NEXUS<i></i></div>
    {#each STEPS as st, i (st.id)}
      <button type="button" class="step" class:done={s.flow.done[i]} class:on={s.step === i} disabled={!s.canGoto(i)} onclick={() => s.enter(i)}>
        <b>{s.flow.done[i] ? '✓' : i + 1}</b>
        <div>{st.title}<small>{s.summary(i)}</small></div>
      </button>
    {/each}
    <div class="foot">
      Setup runs once. Redo it anytime from Settings.
      <br /><br />
      <button type="button" class="skip" onclick={() => s.dismiss()}>Skip for now</button>
      <br /><br />Adel Odeh · AO
    </div>
  </aside>

  <main>
    <div class="k">Step {s.step + 1} of {STEPS.length}</div>
    <h1 class="dots">{STEPS[s.step].heading}</h1>

    {#if id === 'engine'}
      <p class="lead">
        Chroma Nexus drives your lights through OpenRGB, a free open-source driver layer. It is included, and it starts quietly in the background.
      </p>
      <div class="list">
        <div class="row">
          <div>
            <div class="n">OpenRGB</div>
            <div class="d">
              {#if s.busy && !s.probe}Looking for it…
              {:else if s.probe?.source === 'Bundled'}Included with Chroma Nexus
              {:else if s.probe?.source === 'Installed'}Found on this PC
              {:else if s.probe?.source === 'Running'}Already running, left as it is
              {:else}Not found on this PC{/if}
            </div>
          </div>
          {#if s.engineReady}<span class="pill ok">Running</span>
          {:else if s.busy}<span class="pill">Starting…</span>
          {:else}<span class="pill">Stopped</span>{/if}
        </div>
        {#if s.probe?.source === 'Missing'}
          <div class="row">
            <div>
              <div class="n">Install OpenRGB</div>
              <div class="d">Get it from openrgb.org, install it, then come back and check again.</div>
            </div>
            <span class="acts">
              <button type="button" class="btn" onclick={() => openExternal('https://openrgb.org')}>Install OpenRGB</button>
              <button type="button" class="btn ghost" disabled={s.busy} onclick={() => s.runEngine()}>Check again</button>
            </span>
          </div>
        {:else if s.engineReady && (s.probe?.can_elevate || s.saved.smbus_elevated)}
          <div class="row">
            <div>
              <div class="n">Motherboard &amp; memory lighting</div>
              <div class="d">
                {#if s.saved.smbus_elevated}Allowed. OpenRGB starts with administrator rights.
                {:else}These parts need administrator access once. Windows will ask for your permission. Skip this and your fans, strips, mouse and keyboard still work.{/if}
              </div>
            </div>
            {#if s.saved.smbus_elevated}
              <span class="pill ok">Allowed</span>
            {:else if s.probe?.can_elevate}
              <button type="button" class="btn" disabled={s.busy} onclick={() => s.allowElevated()}>Allow access to motherboard &amp; memory lighting</button>
            {/if}
          </div>
        {/if}
        {#if s.engineError}<p class="err">{s.engineError}</p>{/if}
        {#if s.engineReady || s.probe}<PawnioCard />{/if}
      </div>
      <div class="ask">
        <div class="q">{s.engineReady ? 'The lighting engine is ready.' : 'Waiting for the lighting engine.'}<span>Next we look for other RGB apps that fight over your devices.</span></div>
        <button type="button" class="btn pri" disabled={!s.engineReady} onclick={() => s.next()}>Continue</button>
      </div>
    {:else if id === 'apps'}
      <p class="lead">
        Apps from motherboard and device makers take over the same lights. Close the ones you do not need. Apps that would break something else, like audio, are kept unless you say otherwise.
      </p>
      <div class="list">
        {#each s.conflicts as c (c.app_id)}
          {@const kept = s.isKept(c)}
          <div class="row">
            <div>
              <div class="n">{shortAppName(c.name)}</div>
              <div class="d">
                {#if !c.closable}Cannot be closed from here. {c.fix.text}
                {:else if c.warnings.length}{c.warnings[0]}
                {:else}{c.fix.text}{/if}
              </div>
            </div>
            {#if c.closable}
              <span class="seg" role="group" aria-label={`${c.name}: close or keep`}>
                <button type="button" class:on={!kept} onclick={() => (s.keep[c.app_id] = false)}>Close</button>
                <button type="button" class:on={kept} onclick={() => (s.keep[c.app_id] = true)}>Keep</button>
              </span>
            {:else}<span class="pill">Kept</span>{/if}
          </div>
        {:else}
          <div class="row"><div><div class="n">No other RGB apps are running</div><div class="d">Nothing is fighting over your lights.</div></div><span class="pill ok">Clear</span></div>
        {/each}
        {#each s.closed.filter((x) => !s.conflicts.some((c) => c.app_id === x)) as x (x)}
          <div class="row"><div><div class="n">{x}</div><div class="d">Closed</div></div><span class="pill ok">Closed</span></div>
        {/each}
        {#if s.closeNote}<p class="err">{s.closeNote}</p>{/if}
      </div>
      <div class="ask">
        <div class="q">
          Always close these on startup
          <span>When one of the apps you closed comes back, Chroma Nexus closes it again. Apps with warnings only if you chose Close.</span>
        </div>
        <Toggle label="Always close these on startup" checked={s.alwaysClose} onchange={(v) => (s.alwaysClose = v)} />
        <button type="button" class="btn" disabled={s.busy || s.closeTargets.length === 0} onclick={() => s.closeSelected()}>Close selected ({s.closeTargets.length})</button>
        <button type="button" class="btn pri" disabled={s.busy} onclick={() => s.finishApps()}>Continue</button>
      </div>
    {:else if id === 'devices'}
      <p class="lead">
        {#if s.busy}Looking for devices…{:else}Fans and strips on hubs report no lights until sized. We set each one to its maximum automatically. Extra lights that do not exist are harmless.{/if}
      </p>
      <div class="list">
        {#each s.devices as d (d.id)}
          {@const sized = s.sizing?.sized.filter((z) => z.device === d.id) ?? []}
          <div class="row">
            <div>
              <div class="n">{d.name} · {d.zones.length} {d.zones.length === 1 ? 'channel' : 'channels'}</div>
              <div class="d">{d.led_count} lights{sized.length ? ` · ${sized.length} sized automatically` : ''}</div>
              {#if d.led_count}<div class="leds">{#each leds(d) as _, i (i)}<u></u>{/each}</div>{/if}
            </div>
            <span class="pill" class:ok={d.available}>{d.available ? 'Found' : 'Paused'}</span>
          </div>
        {:else}
          {#if !s.busy}<div class="row"><div><div class="n">No devices found yet</div><div class="d">Check that OpenRGB is running, then scan again.</div></div></div>{/if}
        {/each}
      </div>
      <div class="ask">
        <div class="q">{s.devices.length} devices · {s.channels} lighting channels<span>{s.sizing?.failed.length ? `${s.sizing.failed.length} channel(s) could not be sized.` : 'Plug in something new later and it is sized automatically.'}</span></div>
        <button type="button" class="btn" disabled={s.busy} onclick={() => s.findDevices()}>Scan again</button>
        <button type="button" class="btn pri" disabled={s.busy} onclick={() => s.next()}>Continue</button>
      </div>
    {:else if id === 'test'}
      <p class="lead">
        {#if s.phase === 'pick' || s.phase === 'fix' || s.phase === 'found' || s.phase === 'none'}
          Let's find the dark one. Pick the device, then we light its channels one at a time.
        {:else}Each device below is now glowing, one at a time. Just tell us if anything stays dark.{/if}
      </p>
      <div class="list">
        {#each s.devices as d (d.id)}
          {@const st = s.status[d.id] ?? 'wait'}
          <div class="row">
            <div>
              <div class="n">{d.name}{d.zones.length > 1 ? ` · ${d.zones.length} channels` : ''}</div>
              <div class="d">{testable(d) ? `${d.led_count} lights` : d.available ? 'Detected, nothing to light yet' : 'Paused by another app'}</div>
              {#if st === 'lit' && d.led_count}<div class="leds">{#each leds(d) as _, i (i)}<u></u>{/each}</div>{/if}
            </div>
            {#if s.phase === 'pick' && testable(d)}
              <button type="button" class="btn sm" onclick={() => s.startFix(d)}>This one is dark</button>
            {:else}
              <span class="pill" class:ok={st === 'lit'}>{st === 'lit' ? 'Lit' : st === 'testing' ? 'Testing…' : st === 'skipped' ? 'Skipped' : 'Waiting'}</span>
            {/if}
          </div>
        {/each}
      </div>

      {#if s.phase === 'fix' && s.fixDevice && fixZone}
        <div class="ask">
          <div class="q">Is anything lit now on {s.fixDevice.name}?<span>{channelLabel(s.fixDevice, s.fixIndex)} · {fixZone.leds.length} lights. Look at your PC and check each fan and strip.</span></div>
          <button type="button" class="btn" onclick={() => s.answerFix('dark')}>Nothing lit</button>
          <button type="button" class="btn pri" onclick={() => s.answerFix('lit')}>Yes, something is lit</button>
        </div>
      {:else if (s.phase === 'found' || s.phase === 'none') && s.fixDevice}
        <div class="ask">
          <div class="q">
            {#if s.phase === 'found'}Found it: {channelLabel(s.fixDevice, s.fixIndex)}.{:else}Nothing lit on any channel.{/if}
            <span>
              {#if s.phase === 'found'}If only some of the lights glow, set how many are connected. Otherwise send the colors again.
              {:else}Send the colors again, or set how many lights each channel has. Check the cable to the hub too.{/if}
            </span>
          </div>
          <button type="button" class="btn" disabled={s.busy} onclick={() => s.rewrite()}>Send again</button>
          {#if fixZone}<button type="button" class="btn" onclick={() => (zoneFix = { device: s.fixDevice!, zone: fixZone })}>Set channel size</button>{/if}
          {#if hasStaticMode(s.fixDevice) && !s.compatOn}
            <button type="button" class="btn" disabled={s.busy} title="For devices that ignore per-light colors: effects send one solid color" onclick={() => s.enableCompat()}>Turn on compatibility mode</button>
          {:else if s.compatOn}<span class="pill ok">Compatibility on</span>{/if}
          <button type="button" class="btn pri" onclick={() => s.endFix()}>Done</button>
        </div>
      {:else if s.phase === 'pick'}
        <div class="ask">
          <div class="q">Which device is dark?<span>Pick it in the list above.</span></div>
          <button type="button" class="btn" onclick={() => s.runTest()}>Back</button>
        </div>
      {:else}
        <div class="ask">
          <div class="q">Is everything in your PC glowing?<span>If something is dark, we'll show which channel it's on and fix it with you.</span></div>
          <button type="button" class="btn" disabled={s.phase !== 'ask'} onclick={() => s.somethingDark()}>Something's dark</button>
          <button type="button" class="btn pri" disabled={s.phase !== 'ask'} onclick={() => s.next()}>Yes, all lit</button>
        </div>
      {/if}
    {:else}
      <p class="lead">Choose a starting color. You can change it any time, and the Lighting page can save whole looks as scenes.</p>
      <div class="list look">
        <div class="row">
          <div><div class="n">Starting color</div><div class="d">Applied to all your devices now.</div></div>
          <span class="sw" style:background={toHex(s.color)}></span>
        </div>
        <div class="pickrow"><PresetDots value={s.color} colors={PRESETS} onpick={(c) => s.pickColor(c)} /></div>
      </div>
      <div class="ask">
        <div class="q">You are all set.<span>Want more than one color? The Lighting page lets you save looks as scenes and switch between them.</span></div>
        <button type="button" class="btn" onclick={() => finish(true)}>Open Lighting</button>
        <button type="button" class="btn pri" onclick={() => finish(false)}>Finish</button>
      </div>
    {/if}
  </main>

  <WindowControls />
  <Toasts />
  {#if zoneFix}
    <ZoneWizard device={zoneFix.device} zone={zoneFix.zone} onclose={() => (zoneFix = null)} />
  {/if}
</div>

<style>
  .wiz {
    position: fixed;
    inset: 0;
    z-index: 60;
    display: grid;
    grid-template-columns: 320px minmax(0, 1fr);
    background: var(--bg);
    border: 1px solid var(--hair);
    overflow: hidden;
  }
  .amb {
    position: absolute;
    width: 800px;
    height: 520px;
    right: -120px;
    top: -240px;
    background: radial-gradient(closest-side, var(--c), transparent);
    opacity: 0.2;
    filter: blur(40px);
    pointer-events: none;
  }
  .drag {
    position: absolute;
    inset: 0 0 auto 0;
    height: 30px;
    z-index: 20;
  }
  aside {
    border-right: 1px solid var(--hair);
    padding: 34px 28px;
    display: flex;
    flex-direction: column;
    position: relative;
  }
  .brand {
    font-size: 19px;
    line-height: 1;
    margin-bottom: 48px;
  }
  .brand i {
    display: inline-block;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--red);
    margin-left: 3px;
    vertical-align: top;
  }
  .step {
    display: flex;
    gap: 14px;
    padding: 12px 0;
    color: var(--t3);
    font-size: 14px;
    align-items: flex-start;
    text-align: left;
  }
  .step b {
    width: 24px;
    height: 24px;
    border-radius: 50%;
    border: 1px solid var(--hair2);
    display: grid;
    place-items: center;
    font-size: 11px;
    font-weight: 600;
    flex: none;
  }
  .step small {
    display: block;
    font-size: 12px;
    color: var(--t3);
    margin-top: 3px;
  }
  .step.done {
    color: var(--t2);
  }
  .step.done b {
    background: var(--ok);
    border-color: var(--ok);
    color: #000;
  }
  .step.on {
    color: var(--t1);
  }
  .step.on b {
    background: var(--t1);
    color: #000;
    border-color: var(--t1);
  }
  .foot {
    margin-top: auto;
    font-size: 11px;
    color: var(--t3);
  }
  .skip {
    font-size: 11px;
    color: var(--t3);
    text-decoration: underline;
  }
  .skip:hover {
    color: var(--t2);
  }
  main {
    padding: 44px 56px;
    position: relative;
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    overflow-y: auto;
  }
  h1 {
    font-size: 54px;
    line-height: 1;
    margin: 12px 0 14px;
  }
  .lead {
    color: var(--t2);
    font-size: 15px;
    max-width: 560px;
    line-height: 1.6;
  }
  .list {
    margin-top: 30px;
    display: flex;
    flex-direction: column;
    gap: 8px;
    max-width: 720px;
    margin-bottom: 30px;
  }
  .row {
    display: grid;
    grid-template-columns: 1fr auto;
    gap: 16px;
    align-items: center;
    padding: 16px 18px;
    border-radius: 14px;
    background: #ffffff06;
    border: 1px solid var(--hair);
  }
  .n {
    font-size: 15px;
    font-weight: 500;
  }
  .d {
    font-size: 12px;
    color: var(--t3);
    margin-top: 3px;
    max-width: 52ch;
    line-height: 1.5;
  }
  .pill {
    font-size: 12px;
    padding: 6px 12px;
    border-radius: 999px;
    background: #ffffff0d;
    color: var(--t2);
    white-space: nowrap;
  }
  .pill.ok {
    color: var(--ok);
    background: #34c7591a;
  }
  .acts {
    display: flex;
    gap: 8px;
  }
  .leds {
    display: flex;
    gap: 4px;
    margin-top: 8px;
  }
  .leds u {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--c);
    box-shadow: 0 0 6px var(--c);
  }
  .err {
    font-size: 12px;
    color: var(--red);
    line-height: 1.5;
    padding: 4px 4px 0;
  }
  .seg {
    display: inline-flex;
    padding: 3px;
    border-radius: 10px;
    background: #ffffff0d;
  }
  .seg button {
    font-size: 12px;
    padding: 6px 14px;
    border-radius: 8px;
    color: var(--t2);
  }
  .seg button.on {
    background: var(--t1);
    color: #000;
    font-weight: 600;
  }
  .sw {
    width: 28px;
    height: 28px;
    border-radius: 50%;
    box-shadow:
      inset 0 0 0 1px #ffffff26,
      0 0 18px var(--c);
  }
  .pickrow {
    padding: 18px;
    border-radius: 14px;
    background: #ffffff06;
    border: 1px solid var(--hair);
  }
  .ask {
    margin-top: auto;
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 22px 24px;
    border-radius: 16px;
    background: #ffffff08;
    border: 1px solid var(--hair2);
  }
  .ask .q {
    flex: 1;
    font-size: 17px;
    font-weight: 500;
  }
  .ask .q span {
    display: block;
    font-size: 13px;
    color: var(--t2);
    font-weight: 400;
    margin-top: 4px;
  }
  .btn {
    height: 44px;
    padding: 0 20px;
    font-size: 14px;
    font-weight: 600;
    border-radius: 12px;
    border: 1px solid var(--hair2);
    background: transparent;
  }
  .btn.sm {
    height: 32px;
    padding: 0 14px;
    font-size: 12px;
    border-radius: 9px;
  }
  .btn.pri {
    background: var(--t1);
    color: #000;
    border-color: var(--t1);
  }
</style>
