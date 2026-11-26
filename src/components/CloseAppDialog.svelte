<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import type { ClosePreview } from '../lib/conflicts.gen';
  import { closeSummary, shortAppName } from '../lib/conflicts';
  import { conflictsStore as store } from '../lib/stores/conflicts.svelte';
  import { ui } from '../lib/stores/ui.svelte';
  import BiosReinstallNote from './BiosReinstallNote.svelte';

  let { appId, onclose }: { appId: string; onclose: () => void } = $props();

  let preview = $state<ClosePreview | null>(null);
  let includeServices = $state(true);
  let busy = $state(false);
  let phase = $state<'confirm' | 'admin'>('confirm');
  let denied = $state<string[]>([]);

  const conflict = $derived(store.all.find((c) => c.app_id === appId));
  const title = $derived(shortAppName(preview?.name ?? ''));
  const nothing = $derived(!!preview && preview.processes.length === 0 && preview.services.length === 0);
  const hasServices = $derived((preview?.services.length ?? 0) > 0);

  onMount(async () => {
    window.addEventListener('keydown', onkey);
    try {
      preview = await store.preview(appId);
    } catch (e) {
      ui.error(e);
      onclose();
    }
  });
  onDestroy(() => window.removeEventListener('keydown', onkey));

  function onkey(e: KeyboardEvent): void {
    if (e.key === 'Escape' && !busy) onclose();
  }

  async function closeNow(): Promise<void> {
    busy = true;
    try {
      const r = await store.closeApp(appId, includeServices && hasServices);
      ui.toast(closeSummary(r), r.failed.length ? 'error' : 'info');
      if (r.needs_admin) {
        denied = r.failed.map(([n]) => n);
        phase = 'admin';
      } else {
        onclose();
      }
    } catch (e) {
      ui.error(e);
    } finally {
      busy = false;
    }
  }

  async function stopWithAdmin(): Promise<void> {
    busy = true;
    try {
      const r = await store.closeAppElevated(appId);
      ui.toast(closeSummary(r), r.failed.length ? 'error' : 'info');
      onclose();
    } catch (e) {
      ui.error(e);
    } finally {
      busy = false;
    }
  }
</script>

<div class="scrim" role="presentation" onclick={() => !busy && onclose()}>
  <div class="modal" role="dialog" aria-modal="true" aria-label="Close {title}" tabindex="-1" onclick={(e) => e.stopPropagation()} onkeydown={() => {}}>
    <div class="top">
      <div class="k">Close app</div>
      <button type="button" class="btn ghost sm" disabled={busy} onclick={onclose} aria-label="Close dialog">Close</button>
    </div>

    {#if !preview}
      <div class="sub">Checking what is running&hellip;</div>
    {:else if phase === 'admin'}
      <div class="zone">{title}</div>
      <h2 class="dots">ADMIN<br />NEEDED</h2>
      <p class="lead">Some services need administrator rights. Windows will ask you to confirm before they are stopped.</p>
      <ul class="list">
        {#each denied as n (n)}<li><span class="mono">{n}</span></li>{/each}
      </ul>
      <p class="sub fine">The app's other processes are already closed. Startup settings are not changed.</p>
      <div class="foot">
        <button type="button" class="btn" disabled={busy} onclick={onclose}>Not now</button>
        <button type="button" class="btn primary" disabled={busy} onclick={stopWithAdmin}>{busy ? 'Waiting for Windows' : 'Stop with admin'}</button>
      </div>
    {:else}
      <div class="zone">{preview.name}</div>
      <h2 class="dots">CLOSE<br />{title.toUpperCase()}?</h2>

      {#if nothing}
        <p class="lead">Nothing that Chroma Nexus is allowed to close is running for this app. It may be a driver or another component that has to be removed in Windows.</p>
      {:else}
        <p class="lead">This will close exactly the following.</p>
        {#if preview.processes.length}
          <div class="grp">
            <div class="k">Programs</div>
            <ul class="list">
              {#each preview.processes as n (n)}<li><span class="mono">{n}</span></li>{/each}
            </ul>
          </div>
        {/if}
        {#if hasServices}
          <div class="grp">
            <div class="k">Background services</div>
            <label class="opt">
              <input type="checkbox" bind:checked={includeServices} />
              <span>Also stop these services</span>
            </label>
            <ul class="list" class:off={!includeServices}>
              {#each preview.services as s (s.name)}
                <li><span class="mono">{s.name}</span>{#if s.display && s.display !== s.name}<span class="sub">&middot; {s.display}</span>{/if}</li>
              {/each}
            </ul>
          </div>
        {/if}
        {#if preview.kept_services.length}
          <div class="grp">
            <div class="k">Left running</div>
            <ul class="list">
              {#each preview.kept_services as s (s.name)}
                <li><span class="mono">{s.name}</span>{#if s.display && s.display !== s.name}<span class="sub">&middot; {s.display}</span>{/if}</li>
              {/each}
            </ul>
          </div>
        {/if}
      {/if}

      {#each preview.warnings as w (w)}
        <p class="warn"><span class="dot" aria-hidden="true"></span>{w}</p>
      {/each}
      {#if conflict}<BiosReinstallNote {conflict} />{/if}
      {#if !nothing}
        <p class="sub fine">Unsaved work in these programs is lost. Services start again with Windows; startup settings are not changed.</p>
      {/if}

      <div class="foot">
        <button type="button" class="btn" disabled={busy} onclick={onclose}>Cancel</button>
        <button type="button" class="btn primary" disabled={busy || nothing} onclick={closeNow}>{busy ? 'Closing' : 'Close now'}</button>
      </div>
    {/if}
  </div>
</div>

<style>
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
    font-size: 40px;
    line-height: 0.95;
    font-weight: 900;
    overflow-wrap: anywhere;
  }
  .lead {
    font-size: 14px;
    line-height: 1.6;
    color: var(--t2);
  }
  .grp {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .list {
    list-style: none;
    padding: 10px 14px;
    margin: 0;
    border-radius: var(--r-md);
    background: var(--fill-2);
    border: 1px solid var(--hair2);
    font-size: 13px;
    line-height: 1.8;
    max-height: 170px;
    overflow-y: auto;
  }
  .list.off {
    opacity: 0.45;
  }
  .opt {
    display: flex;
    align-items: center;
    gap: 10px;
    font-size: 13px;
    color: var(--t2);
  }
  .warn {
    display: flex;
    gap: 10px;
    align-items: flex-start;
    font-size: 13px;
    line-height: 1.55;
    color: var(--t1);
  }
  .dot {
    width: 7px;
    height: 7px;
    margin-top: 7px;
    border-radius: 50%;
    background: var(--red);
    flex: none;
  }
  .foot {
    display: flex;
    justify-content: flex-end;
    gap: 10px;
    margin-top: 6px;
  }
</style>
