<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import type { AudioOutputs } from '../lib/audio.gen';
  import { api } from '../lib/backend-ref';
  import { backendLabel } from '../lib/leds';
  import { openExternal, pickFile, pickSavePath, revealInFolder } from '../lib/platform';
  import { diagnosticsFileName } from '../lib/pawnio';
  import { conflictState, ruleLabel } from '../lib/conflicts';
  import { conflictsStore as cstore } from '../lib/stores/conflicts.svelte';
  import { devicesStore } from '../lib/stores/devices.svelte';
  import { statusStore } from '../lib/stores/status.svelte';
  import { settingsStore as store } from '../lib/stores/settings.svelte';
  import { setupStore } from '../lib/stores/setup.svelte';
  import { sceneLabel } from '../lib/scenes';
  import { profilesStore } from '../lib/stores/profiles.svelte';
  import { ui } from '../lib/stores/ui.svelte';
  import { updatesStore as upd } from '../lib/stores/updates.svelte';
  import { progressPercent } from '../lib/updates';
  import BackendStatus from './BackendStatus.svelte';
  import BiosReinstallNote from './BiosReinstallNote.svelte';
  import CloseAppDialog from './CloseAppDialog.svelte';
  import OpenRgbSetupGuide from './OpenRgbSetupGuide.svelte';
  import PageHeader from './PageHeader.svelte';
  import PawnioCard from './PawnioCard.svelte';
  import Toggle from './Toggle.svelte';

  const s = $derived(store.value);
  const bootScene = $derived(profilesStore.active ?? s?.last_profile ?? null);

  let host = $state('');
  let port = $state('');
  let exe = $state('');
  let synced = $state(false);
  let showApps = $state(false);
  let closing = $state<string | null>(null);
  const devName = (id: string) => devicesStore.devices.find((d) => d.id === id)?.name ?? id;

  $effect(() => {
    const v = store.value;
    if (v && !synced) {
      host = v.openrgb.host;
      port = String(v.openrgb.port);
      exe = v.openrgb.exe_path ?? '';
      synced = true;
    }
  });

  function commitHost(): void {
    const h = host.trim();
    if (!s) return;
    if (!h) host = s.openrgb.host;
    else if (h !== s.openrgb.host) store.updateOpenRgb({ host: h });
  }

  function commitPort(): void {
    if (!s) return;
    const n = Number(port);
    if (!Number.isInteger(n) || n < 1 || n > 65535) {
      port = String(s.openrgb.port);
      ui.toast('Port must be between 1 and 65535', 'error');
      return;
    }
    if (n !== s.openrgb.port) store.updateOpenRgb({ port: n });
  }

  function commitExe(): void {
    if (!s) return;
    const v = exe.trim() || null;
    if (v !== s.openrgb.exe_path) store.updateOpenRgb({ exe_path: v });
  }

  async function browse(): Promise<void> {
    const p = await pickFile({ title: 'Select OpenRGB.exe', filters: [{ name: 'OpenRGB', extensions: ['exe'] }] });
    if (p === undefined) ui.toast('File dialog unavailable. Type the path instead.');
    else if (p) {
      exe = p;
      commitExe();
    }
  }

  async function locate(): Promise<void> {
    try {
      const p = await api().openrgbLocate();
      if (p) {
        exe = p;
        commitExe();
        ui.toast('OpenRGB found');
      } else ui.toast('OpenRGB was not found. Use Browse to point to it.', 'error');
    } catch (e) {
      ui.error(e);
    }
  }

  let exporting = $state(false);

  let audio = $state<AudioOutputs>({ outputs: [], resolved_id: null });
  let level = $state(0);
  let meterTimer: ReturnType<typeof setInterval> | undefined;
  const audioChoice = $derived.by(() => {
    const v = s?.audio_source ?? 'auto';
    return v === 'auto' || v === 'default' || audio.outputs.some((o) => o.id === v) ? v : 'auto';
  });
  const audioNow = $derived(audio.outputs.find((o) => o.id === audio.resolved_id)?.name ?? null);

  async function loadOutputs(): Promise<void> {
    try {
      audio = await api().listAudioOutputs();
    } catch {
      /* the picker keeps its last list */
    }
  }

  async function pickAudio(value: string): Promise<void> {
    await store.setAudioSource(value);
    await loadOutputs();
  }

  onMount(() => {
    void loadOutputs();
    void api().audioMeter(true).catch(() => {});
    meterTimer = setInterval(() => {
      api()
        .audioLevels()
        .then((l) => (level = l.status === 'active' ? Math.min(1, Math.max(0, l.level)) : 0))
        .catch(() => (level = 0));
    }, 100);
  });

  onDestroy(() => {
    clearInterval(meterTimer);
    void api().audioMeter(false).catch(() => {});
  });

  async function exportDebug(): Promise<void> {
    const p = await pickSavePath({
      title: 'Export debug log',
      defaultPath: diagnosticsFileName(),
      filters: [{ name: 'Zip archive', extensions: ['zip'] }]
    });
    if (p === undefined) return ui.toast('File dialog unavailable.');
    if (!p) return;
    exporting = true;
    try {
      const out = await api().exportDiagnostics(p);
      ui.toast('Debug log saved', 'info', 9000, { label: 'Show in folder', run: () => void revealInFolder(out) });
    } catch (e) {
      ui.error(e);
    } finally {
      exporting = false;
    }
  }

  async function launch(): Promise<void> {
    try {
      await api().openrgbLaunch();
    } catch (e) {
      ui.error(e);
    }
  }
</script>

<main>
  <PageHeader kicker="Preferences" title="SETTINGS" />

  {#if s}
    <section>
      <h2 class="k">Setup</h2>
      <div class="card group">
        <div class="item">
          <div>
            <div class="t">Run setup again</div>
            <div class="sub">Start the lighting engine, free your devices from other RGB apps, size fans and strips, and test everything.</div>
          </div>
          <button type="button" class="btn sm" onclick={() => setupStore.restart()}>Run setup again</button>
        </div>
        {#if setupStore.saved.always_close.length}
          <div class="item col">
            <div><div class="t">Always closed on startup</div><div class="sub">Chroma Nexus closes these apps whenever they start.</div></div>
            {#each setupStore.saved.always_close as id (id)}
              <div class="li">
                <span class="nm">{cstore.all.find((c) => c.app_id === id)?.name ?? id}</span>
                <button type="button" class="btn ghost sm" onclick={() => setupStore.forget(id)}>Remove</button>
              </div>
            {/each}
          </div>
        {/if}
      </div>
    </section>

    <section>
      <h2 class="k">General</h2>
      <div class="card group">
        <div class="item">
          <div><div class="t">Start minimized</div><div class="sub">Launch to the tray without opening the window.</div></div>
          <Toggle label="Start minimized" checked={s.start_minimized} onchange={(v) => store.update({ start_minimized: v })} />
        </div>
        <div class="item">
          <div><div class="t">Start with Windows</div><div class="sub">Open Chroma Nexus when you sign in.</div></div>
          <Toggle label="Start with Windows" checked={s.autostart} onchange={(v) => store.update({ autostart: v })} />
        </div>
        <div class="item">
          <div>
            <div class="t">Apply last scene on boot</div>
            <div class="sub">{bootScene ? `Restores "${sceneLabel(bootScene)}" when your devices appear.` : 'Pick a startup scene on the Lighting page.'}</div>
          </div>
          <Toggle label="Apply last scene on boot" checked={s.apply_last_on_boot} onchange={(v) => store.update({ apply_last_on_boot: v })} />
        </div>
        <div class="item">
          <div>
            <div class="t">Memory saver</div>
            <div class="sub">Release the window from memory a minute after hiding to the tray. Lighting keeps running.</div>
          </div>
          <Toggle label="Memory saver" checked={s.destroy_webview_when_hidden} onchange={(v) => store.update({ destroy_webview_when_hidden: v })} />
        </div>
      </div>
    </section>

    <section>
      <h2 class="k">Audio source</h2>
      <div class="card group">
        <div class="item col">
          <div class="row">
            <div>
              <div class="t">Audio source</div>
              <div class="sub">Reactive scenes listen to this output. Pick where your game sound plays.</div>
            </div>
            <select class="field sel" aria-label="Audio source" value={audioChoice} onfocus={loadOutputs} onchange={(e) => pickAudio(e.currentTarget.value)}>
              <option value="auto">Auto (Sonar Gaming if present)</option>
              <option value="default">Windows default</option>
              {#each audio.outputs as o (o.id)}
                <option value={o.id}>{o.name}</option>
              {/each}
            </select>
          </div>
          <div class="meter" role="meter" aria-label="Audio level" aria-valuemin="0" aria-valuemax="1" aria-valuenow={level}>
            <div class="fill" style:width="{level * 100}%"></div>
          </div>
          {#if audioNow}<div class="sub">Listening to {audioNow}</div>{/if}
        </div>
      </div>
    </section>

    <section>
      <h2 class="k">OpenRGB</h2>
      <PawnioCard />
      {#if statusStore.needsOpenRgbSetup}
        <OpenRgbSetupGuide />
      {:else}
        <div class="card group">
          <div class="item stat"><BackendStatus variant="full" only="openrgb" /></div>
          <div class="item">
            <div class="t">Server</div>
            <div class="pair">
              <input class="field mono" aria-label="Host" bind:value={host} onblur={commitHost} onkeydown={(e) => e.key === 'Enter' && (e.currentTarget as HTMLInputElement).blur()} />
              <input class="field mono port" aria-label="Port" inputmode="numeric" bind:value={port} onblur={commitPort} onkeydown={(e) => e.key === 'Enter' && (e.currentTarget as HTMLInputElement).blur()} />
            </div>
          </div>
          <div class="item col">
            <div class="row">
              <div><div class="t">OpenRGB.exe</div><div class="sub">Leave empty to search standard install locations.</div></div>
              <div class="btns">
                <button type="button" class="btn sm" onclick={locate}>Locate</button>
                <button type="button" class="btn sm" onclick={browse}>Browse</button>
              </div>
            </div>
            <input class="field mono" placeholder="Auto" aria-label="OpenRGB path" bind:value={exe} onblur={commitExe} onkeydown={(e) => e.key === 'Enter' && (e.currentTarget as HTMLInputElement).blur()} />
          </div>
          <div class="item">
            <div><div class="t">Launch automatically</div><div class="sub">Start OpenRGB in the background when its server is not running.</div></div>
            <Toggle label="Launch OpenRGB automatically" checked={s.openrgb.auto_launch} onchange={(v) => store.updateOpenRgb({ auto_launch: v })} />
          </div>
          <div class="item">
            <div class="t">Server control</div>
            <div class="btns">
              <button type="button" class="btn sm" onclick={launch}>Launch OpenRGB</button>
              <button type="button" class="btn sm" onclick={() => devicesStore.rescan()}>Rescan devices</button>
            </div>
          </div>
        </div>
      {/if}
    </section>

    <section>
      <h2 class="k">Backend priority</h2>
      <div class="card group">
        <div class="item col">
          <div class="sub">When one device is reachable through two backends, the higher one controls it.</div>
          {#each s.prefer_backend as id, i (id)}
            <div class="prio">
              <span class="mono idx">{i + 1}</span>
              <span class="nm">{backendLabel(id)}</span>
              <span class="btns">
                <button type="button" class="btn ghost sm" disabled={i === 0} aria-label="Move up" onclick={() => store.movePriority(id, -1)}>Up</button>
                <button type="button" class="btn ghost sm" disabled={i === s.prefer_backend.length - 1} aria-label="Move down" onclick={() => store.movePriority(id, 1)}>Down</button>
              </span>
            </div>
          {/each}
        </div>
      </div>
    </section>

    <section>
      <h2 class="k">Windows Dynamic Lighting</h2>
      <div class="card group">
        <div class="item stat"><BackendStatus variant="full" only="dynlight" /></div>
        <div class="item col">
          <div class="sub">
            Dynamic Lighting controls HID LampArray devices built into Windows 11. To let Chroma Nexus drive them in the
            background, turn on <b>Use Dynamic Lighting on my devices</b> and set <b>Chroma Nexus</b> as the background
            light controller in Windows settings.
          </div>
          <div>
            <button type="button" class="btn sm" onclick={() => openExternal('ms-settings:personalization-lighting')}>Open Lighting settings</button>
          </div>
        </div>
      </div>
    </section>

    <section>
      <h2 class="k">Conflicts</h2>
      <div class="card group">
        <div class="item">
          <div>
            <div class="t">Yield automatically</div>
            <div class="sub">Stop writing to devices that a running vendor app is controlling, and resume when it closes.</div>
          </div>
          <Toggle label="Yield automatically" checked={cstore.settings.auto_yield} onchange={(v) => cstore.setAutoYield(v)} />
        </div>
        <div class="item col">
          <div class="row">
            <div><div class="t">Rules</div><div class="sub">Devices and apps that Chroma Nexus handles specially.</div></div>
            <button type="button" class="btn sm" onclick={() => cstore.rescan()}>Rescan</button>
          </div>
          {#each cstore.settings.rules as r, i (i)}
            <div class="li">
              <span class="nm">{ruleLabel(r, devName)}</span>
              <button type="button" class="btn ghost sm" onclick={() => cstore.removeRule(i)}>Remove</button>
            </div>
          {:else}
            <div class="sub">No rules.</div>
          {/each}
        </div>
        <div class="item col">
          <div><div class="t">Dismissed</div><div class="sub">Apps whose banner you hid. Devices still yield.</div></div>
          {#each cstore.settings.dismissed as id (id)}
            <div class="li">
              <span class="nm">{cstore.all.find((c) => c.app_id === id)?.name ?? id}</span>
              <button type="button" class="btn ghost sm" onclick={() => cstore.restore(id)}>Restore</button>
            </div>
          {:else}
            <div class="sub">Nothing dismissed.</div>
          {/each}
        </div>
        <div class="item col">
          <button type="button" class="fold" aria-expanded={showApps} onclick={() => (showApps = !showApps)}>
            <span class="t">Apps detected now</span>
            <span class="mono sub">{cstore.all.length} {showApps ? '−' : '+'}</span>
          </button>
          {#if showApps}
            {#each cstore.all as c (c.app_id)}
              {@const st = conflictState(c, cstore.settings)}
              <div class="li">
                <span class="nm">{c.name} <span class="sub">&middot; {c.running_processes.concat(c.running_services).join(', ') || 'running'}</span></span>
                <span class="acts">
                  {#if c.closable}
                    <button type="button" class="btn sm" onclick={() => (closing = c.app_id)}>Close app</button>
                  {/if}
                  <span class="badge">{st === 'visible' ? c.severity : st}</span>
                </span>
              </div>
              <BiosReinstallNote conflict={c} compact />
            {:else}
              <div class="sub">No known conflicting apps are running.</div>
            {/each}
          {/if}
        </div>
      </div>
    </section>

    {#if closing}
      <CloseAppDialog appId={closing} onclose={() => (closing = null)} />
    {/if}

    <section>
      <h2 class="k">Help &amp; feedback</h2>
      <div class="card group">
        <div class="item">
          <div>
            <div class="t">Export debug log</div>
            <div class="sub">Saves a zip with recent logs, your settings and a list of your devices, so a problem can be diagnosed. Your user name and serial numbers are removed.</div>
          </div>
          <button type="button" class="btn sm" disabled={exporting} onclick={exportDebug}>{exporting ? 'Saving…' : 'Export debug log'}</button>
        </div>
      </div>
    </section>

    <section class="about">
      <h2 class="k">About</h2>
      <div class="card group">
        <div class="item">
          <div>
            <div class="t">Chroma Nexus {upd.version}</div>
            <div class="sub">
              {#if upd.phase === 'checking'}Checking for updates…
              {:else if upd.phase === 'downloading'}Downloading update {upd.info?.version}{progressPercent(upd.progress) === null ? '' : ` (${progressPercent(upd.progress)}%)`}…
              {:else if upd.phase === 'available' && upd.info}Version {upd.info.version} is available.
              {:else if upd.upToDate}You are on the latest version.
              {:else}By Adel Odeh (AO)
              {/if}
            </div>
          </div>
          <div class="btns">
            {#if upd.phase === 'available'}
              <button type="button" class="btn sm primary" onclick={() => upd.install()}>Install &amp; restart</button>
            {:else}
              <button type="button" class="btn sm" disabled={upd.phase === 'checking' || upd.phase === 'downloading'} onclick={() => upd.check(true)}>Check for updates</button>
            {/if}
          </div>
        </div>
        <div class="item">
          <div>
            <div class="t">Check for updates automatically</div>
            <div class="sub">Looks for a new version shortly after start, at most once a day.</div>
          </div>
          <Toggle label="Check for updates automatically" checked={s.auto_update} onchange={(v) => store.update({ auto_update: v })} />
        </div>
        <div class="item">
          <div class="t">Author</div>
          <div class="sub">Adel Odeh (AO)</div>
        </div>
        <div class="item">
          <div class="t">Links</div>
          <div class="btns">
            <button type="button" class="btn sm" onclick={() => openExternal('https://github.com/aodeh86/ChromaNexus')}>GitHub</button>
            <button type="button" class="btn sm" onclick={() => openExternal('https://github.com/aodeh86/ChromaNexus/releases')}>Releases</button>
          </div>
        </div>
      </div>
    </section>
  {/if}
</main>

<style>
  main {
    padding: 30px 34px 40px;
    overflow-y: auto;
    min-width: 0;
  }
  main > :global(.hero) {
    padding-right: 70px;
  }
  section {
    max-width: 760px;
    margin-bottom: 30px;
  }
  h2 {
    font-weight: 400;
    margin-bottom: 12px;
  }
  .group {
    display: flex;
    flex-direction: column;
  }
  .item {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 24px;
    padding: 16px 20px;
  }
  .item + .item {
    border-top: 1px solid var(--hair);
  }
  .item.col {
    flex-direction: column;
    align-items: stretch;
    gap: 12px;
  }
  .item.col .row {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 24px;
  }
  .item.stat {
    display: block;
  }
  .t {
    font-size: 14px;
    font-weight: 500;
  }
  .sub {
    margin-top: 2px;
    max-width: 58ch;
  }
  .sub b {
    color: var(--t2);
    font-weight: 500;
  }
  .btns {
    display: flex;
    gap: 8px;
  }
  .pair {
    display: flex;
    gap: 8px;
  }
  .pair .field {
    width: 150px;
  }
  .pair .port {
    width: 84px;
  }
  .prio {
    display: grid;
    grid-template-columns: 20px 1fr auto;
    align-items: center;
    gap: 12px;
    padding: 8px 4px;
    font-size: 14px;
  }
  .idx {
    color: var(--t3);
    font-size: 11px;
  }
  .li {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    font-size: 13px;
    padding: 2px 0;
  }
  .acts {
    display: flex;
    align-items: center;
    gap: 10px;
    flex: none;
  }
  .fold {
    display: flex;
    justify-content: space-between;
    align-items: center;
    width: 100%;
    text-align: left;
  }
  .about {
    margin-top: 6px;
  }
  .sel {
    width: 300px;
    max-width: 100%;
  }
  .meter {
    height: 3px;
    border-radius: 2px;
    background: var(--fill-2);
    overflow: hidden;
  }
  .meter .fill {
    height: 100%;
    background: var(--t1);
    transition: width 0.1s linear;
  }
</style>
