<script lang="ts">
  import { notesExcerpt, progressPercent } from '../lib/updates';
  import { updatesStore as u } from '../lib/stores/updates.svelte';

  const pct = $derived(progressPercent(u.progress));
  const excerpt = $derived(notesExcerpt(u.info?.notes ?? null));
</script>

{#if u.showBanner && u.info}
  <div class="update" role="status" aria-live="polite">
    <div class="body">
      <div class="head">
        <span class="dot" aria-hidden="true"></span>
        <span class="t">Update {u.info.version} available</span>
      </div>
      {#if u.phase === 'downloading'}
        <div class="sub">{pct === null ? 'Downloading…' : `Downloading… ${pct}%`}</div>
        <div class="bar" aria-hidden="true"><i style:width={pct === null ? '35%' : `${pct}%`} class:ind={pct === null}></i></div>
      {:else if excerpt}
        <div class="sub note">{excerpt}</div>
      {/if}
    </div>
    {#if u.phase === 'available'}
      <div class="btns">
        <button type="button" class="btn sm primary" onclick={() => u.install()}>Install &amp; restart</button>
        <button type="button" class="btn sm ghost" onclick={() => u.dismiss()}>Later</button>
      </div>
    {/if}
  </div>
{/if}

<style>
  .update {
    position: absolute;
    right: 22px;
    bottom: 22px;
    z-index: 39;
    display: flex;
    align-items: center;
    gap: 18px;
    padding: 14px 18px;
    max-width: 480px;
    border-radius: var(--r-lg);
    background: var(--s2);
    border: 1px solid var(--hair2);
    box-shadow: 0 12px 40px #000a;
  }
  .head {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--c);
    flex: none;
  }
  .t {
    font-size: 14px;
    font-weight: 500;
  }
  .note {
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .bar {
    margin-top: 8px;
    height: 3px;
    width: 220px;
    border-radius: 2px;
    background: var(--hair2);
    overflow: hidden;
  }
  .bar i {
    display: block;
    height: 100%;
    background: var(--c);
    transition: width 0.2s ease;
  }
  .btns {
    display: flex;
    gap: 6px;
    flex: none;
  }
</style>
