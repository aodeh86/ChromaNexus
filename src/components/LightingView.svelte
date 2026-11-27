<script lang="ts">
  import { paramsFromRef } from '../lib/effects';
  import { pickFile, pickSavePath } from '../lib/platform';
  import { builtinKey, builtinsIn, favoriteScenes, liveTab, tabCounts, type SceneMeta, type TabKey } from '../lib/scenes';
  import { effectsStore as fx } from '../lib/stores/effects.svelte';
  import { profilesStore as store } from '../lib/stores/profiles.svelte';
  import { settingsStore } from '../lib/stores/settings.svelte';
  import { ui } from '../lib/stores/ui.svelte';
  import LightingEditor from './LightingEditor.svelte';
  import SceneTabs from './SceneTabs.svelte';
  import SceneTile from './SceneTile.svelte';
  import Toggle from './Toggle.svelte';

  let menu = $state<string | null>(null);
  let renaming = $state<string | null>(null);
  let renameText = $state('');
  let confirmDelete = $state<string | null>(null);
  let pathPrompt = $state<{ mode: 'import' | 'export'; name: string } | null>(null);
  let pathText = $state('');

  const boot = $derived(settingsStore.value?.last_profile ?? null);
  const active = $derived(fx.active);
  const builtin = $derived(fx.builtin as SceneMeta[]);
  const userNames = $derived(store.list.map((p) => p.name));
  const favs = $derived(favoriteScenes(fx.favorites, builtin, userNames));
  const counts = $derived(tabCounts(builtin, store.list.length, favs.builtin.length + favs.user.length));
  const tab = $derived<TabKey>(fx.tab ?? 'fps');
  const tiles = $derived(builtinsIn(builtin, tab));
  const liveBuiltin = $derived(store.active?.startsWith('builtin:') ? store.active.slice(8) : null);
  const builtinLive = (name: string): boolean => liveBuiltin === name && active !== null;

  $effect(() => {
    void store.list;
    fx.refreshSceneEffects();
  });
  // First visit: remembered tab, else the tab of the live scene (once scenes are known).
  $effect(() => {
    if (fx.tab === null && builtin.length > 0) fx.initTab(liveTab(store.active, builtin, userNames));
  });

  async function applyBuiltin(name: string): Promise<void> {
    await fx.applyBuiltin(name);
  }

  async function apply(name: string): Promise<void> {
    if (await store.apply(name)) {
      const r = store.lastReport?.report;
      if (r && r.missing.length > 0) ui.toast(`${name} applied. ${r.missing.length} saved ${r.missing.length === 1 ? 'device is' : 'devices are'} not connected.`);
    }
  }

  function startRename(name: string): void {
    renaming = name;
    renameText = name;
    menu = null;
  }

  async function commitRename(): Promise<void> {
    const from = renaming;
    renaming = null;
    if (!from) return;
    const to = renameText.trim();
    if (!to || to === from) return;
    if (store.exists(to)) {
      ui.toast(`A scene named "${to}" already exists`, 'error');
      return;
    }
    if ((await store.rename(from, to)) && boot === from) await settingsStore.update({ last_profile: to });
  }

  async function remove(name: string): Promise<void> {
    if (confirmDelete !== name) {
      confirmDelete = name;
      return;
    }
    confirmDelete = null;
    menu = null;
    if ((await store.remove(name)) && boot === name) await settingsStore.update({ last_profile: null });
  }

  async function setBoot(name: string): Promise<void> {
    menu = null;
    await settingsStore.update({ last_profile: name, apply_last_on_boot: true });
    ui.toast(`"${name}" will be applied at startup`);
  }

  async function startImport(): Promise<void> {
    const p = await pickFile({ title: 'Import scene', filters: [{ name: 'Scene', extensions: ['json'] }] });
    if (p === undefined) {
      pathPrompt = { mode: 'import', name: '' };
      pathText = '';
    } else if (p) if (await store.import(p)) ui.toast('Scene imported');
  }

  async function startExport(name: string): Promise<void> {
    menu = null;
    const p = await pickSavePath({ title: 'Export scene', defaultPath: `${name}.json`, filters: [{ name: 'Scene', extensions: ['json'] }] });
    if (p === undefined) {
      pathPrompt = { mode: 'export', name };
      pathText = `${name}.json`;
    } else if (p) if (await store.export(name, p)) ui.toast('Scene exported');
  }

  async function submitPath(): Promise<void> {
    const pp = pathPrompt;
    const p = pathText.trim();
    if (!pp || !p) return;
    pathPrompt = null;
    if (pp.mode === 'import') {
      if (await store.import(p)) ui.toast('Scene imported');
    } else if (await store.export(pp.name, p)) ui.toast('Scene exported');
  }
</script>

{#snippet builtinTile(b: SceneMeta)}
  {@const bi = fx.info(b.effect.id)}
  {@const bp = bi ? paramsFromRef(bi, b.effect.params) : null}
  <SceneTile
    name={b.name}
    description={b.description}
    live={builtinLive(b.name)}
    info={bi}
    colors={bp?.colors}
    speed={bp?.speed}
    brightness={bp?.brightness}
    onapply={() => applyBuiltin(b.name)}
    starred={fx.isFavorite(builtinKey(b.name))}
    ontoggleStar={() => fx.toggleFavorite(builtinKey(b.name))}
  />
{/snippet}

<svelte:window onclick={() => (menu = null)} />

<main>
  <header class="top">
    <h1 class="dots">LIGHTING</h1>
    <div class="side">
      {#if tab === 'mine'}<button type="button" class="btn sm" onclick={startImport}>Import</button>{/if}
      <div class="sw">
        <span>Lights {active ? 'on' : 'off'}</span>
        <Toggle label="Lights on" checked={active !== null} onchange={(v) => fx.setOn(v)} />
      </div>
    </div>
  </header>

  {#if pathPrompt}
    <form
      class="path card"
      onsubmit={(e) => {
        e.preventDefault();
        submitPath();
      }}
    >
      <span class="sub">{pathPrompt.mode === 'import' ? 'Path of the scene file to import' : `Where to save "${pathPrompt.name}"`}</span>
      <input class="field mono" bind:value={pathText} aria-label="File path" />
      <button type="submit" class="btn">OK</button>
      <button type="button" class="btn ghost" onclick={() => (pathPrompt = null)}>Cancel</button>
    </form>
  {/if}

  <div class="tabwrap">
    <SceneTabs active={tab} {counts} onselect={(t) => fx.setTab(t)} />
  </div>

  {#if tab === 'mine'}
    <div class="grid" aria-label="My scenes">
      {#each store.list as p (p.name)}
        {@const isLive = store.active === p.name}
        {@const se = fx.sceneEffects[p.name]}
        {@const si = se ? fx.info(se.id) : undefined}
        {@const sp = se && si ? paramsFromRef(si, se.params) : null}
        <SceneTile
          name={p.name}
          description={se ? `${fx.name(se.id)} effect` : `${p.device_count} devices`}
          live={isLive}
          info={si}
          colors={sp?.colors}
          speed={sp?.speed}
          brightness={sp?.brightness}
          onapply={() => apply(p.name)}
          starred={fx.isFavorite(p.name)}
          ontoggleStar={() => fx.toggleFavorite(p.name)}
        >
          {#snippet title()}
            {#if renaming === p.name}
              <!-- svelte-ignore a11y_autofocus -->
              <input
                class="field rn"
                bind:value={renameText}
                autofocus
                aria-label="New name"
                onblur={commitRename}
                onkeydown={(e) => {
                  if (e.key === 'Enter') (e.currentTarget as HTMLInputElement).blur();
                  if (e.key === 'Escape') renaming = null;
                }}
              />
            {:else}
              <button type="button" class="nmbtn dots" aria-pressed={isLive} onclick={() => apply(p.name)}>{p.name.toUpperCase()}</button>
            {/if}
          {/snippet}
          {#snippet extra()}
            {#if boot === p.name}<span class="tag dim">Startup</span>{/if}
            <span class="menuwrap">
              <button
                type="button"
                class="btn ghost sm dotsbtn"
                aria-label="Scene actions"
                aria-haspopup="menu"
                aria-expanded={menu === p.name}
                onclick={(e) => {
                  e.stopPropagation();
                  menu = menu === p.name ? null : p.name;
                  confirmDelete = null;
                }}>&hellip;</button
              >
              {#if menu === p.name}
                <div class="menu" role="menu" tabindex="-1" onclick={(e) => e.stopPropagation()} onkeydown={() => {}}>
                  <button type="button" role="menuitem" onclick={() => startRename(p.name)}>Rename</button>
                  <button type="button" role="menuitem" disabled={boot === p.name} onclick={() => setBoot(p.name)}>Use at startup</button>
                  <button type="button" role="menuitem" onclick={() => startExport(p.name)}>Export</button>
                  <button type="button" role="menuitem" class="danger" onclick={() => remove(p.name)}>{confirmDelete === p.name ? 'Confirm delete' : 'Delete'}</button>
                </div>
              {/if}
            </span>
          {/snippet}
        </SceneTile>
      {:else}
        <div class="empty sub">No scenes yet. Shape a look on the right and press Save as my scene.</div>
      {/each}
    </div>
  {:else if tab === 'favorites'}
    <div class="grid" aria-label="Favourite scenes">
      {#each favs.builtin as b (b.name)}
        {@render builtinTile(b)}
      {/each}
      {#each favs.user as name (name)}
        {@const se = fx.sceneEffects[name]}
        {@const si = se ? fx.info(se.id) : undefined}
        {@const sp = se && si ? paramsFromRef(si, se.params) : null}
        <SceneTile
          {name}
          description={se ? `${fx.name(se.id)} effect` : 'My scene'}
          live={store.active === name}
          info={si}
          colors={sp?.colors}
          speed={sp?.speed}
          brightness={sp?.brightness}
          onapply={() => apply(name)}
          starred={true}
          ontoggleStar={() => fx.toggleFavorite(name)}
        />
      {/each}
      {#if favs.builtin.length + favs.user.length === 0}
        <div class="empty sub">Star a scene to pin it here.</div>
      {/if}
    </div>
  {:else}
    <div class="grid" aria-label="Scenes">
      {#each tiles as b (b.name)}
        {@render builtinTile(b)}
      {:else}
        <div class="empty sub">Nothing in this category yet.</div>
      {/each}
    </div>
  {/if}
</main>

<LightingEditor />

<style>
  main {
    padding: 26px 28px;
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    overflow: hidden;
  }
  .top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
  }
  h1 {
    font-size: 40px;
    line-height: 1;
    font-weight: 900;
  }
  .side {
    display: flex;
    align-items: center;
    gap: 14px;
  }
  .sw {
    display: flex;
    align-items: center;
    gap: 10px;
    font-size: 13px;
    color: var(--t2);
  }
  .path {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto auto;
    gap: 16px;
    align-items: center;
    padding: 16px 18px;
    margin-top: 14px;
  }
  .tabwrap {
    margin: 20px 0 16px;
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 10px;
    overflow-y: auto;
    align-content: start;
    padding: 2px 4px 2px 0;
    min-height: 0;
    flex: 1;
  }
  @media (max-width: 1240px) {
    .grid {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
  }
  .rn {
    width: 100%;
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
    border: 1px solid var(--hair2);
    color: var(--t2);
  }
  .menuwrap {
    position: relative;
  }
  .dotsbtn {
    padding: 0 8px;
    letter-spacing: 0.1em;
  }
  .menu {
    position: absolute;
    right: 0;
    top: 100%;
    z-index: 20;
    min-width: 150px;
    padding: 6px;
    border-radius: var(--r-lg);
    background: var(--s1);
    border: 1px solid var(--hair2);
    box-shadow: 0 20px 60px #000a;
    display: flex;
    flex-direction: column;
  }
  .menu button {
    text-align: left;
    padding: 8px 10px;
    border-radius: 8px;
    font-size: 12px;
    color: var(--t2);
  }
  .menu button:hover:not(:disabled) {
    background: var(--fill-2);
    color: var(--t1);
  }
  .menu button:disabled {
    opacity: 0.4;
  }
  .menu .danger {
    color: #ff7a7a;
  }
  .empty {
    padding: 14px 4px;
    grid-column: 1 / -1;
  }
</style>
