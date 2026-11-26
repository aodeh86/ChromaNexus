<script lang="ts">
  import type { Conflict } from '../lib/conflicts.gen';
  import { biosSteps } from '../lib/conflicts';

  let { conflict, compact = false }: { conflict: Conflict; compact?: boolean } = $props();

  const hint = $derived(conflict.bios_reinstall);
  let open = $state(false);
</script>

{#if hint}
  <div class="note" class:compact>
    <div class="t">Comes back after uninstalling?</div>
    <p class="sub">
      Your {hint.vendor} motherboard reinstalls it. In the BIOS, disable <b>{hint.setting}</b> ({hint.path_hint}).
      {#if conflict.windows_auto_install_hint}{conflict.windows_auto_install_hint}{/if}
    </p>
    <button type="button" class="how" aria-expanded={open} onclick={() => (open = !open)}>How to {open ? '−' : '+'}</button>
    {#if open}
      <ol class="steps">
        {#each biosSteps(hint) as s (s)}<li>{s}</li>{/each}
      </ol>
    {/if}
  </div>
{/if}

<style>
  .note {
    margin-top: 10px;
    padding: 10px 14px;
    border-radius: var(--r-md);
    background: var(--fill-2);
    border: 1px solid var(--hair2);
    display: flex;
    flex-direction: column;
    gap: 4px;
    align-items: flex-start;
  }
  .t {
    font-size: 13px;
    font-weight: 500;
  }
  .sub b {
    color: var(--t2);
    font-weight: 500;
  }
  p {
    margin: 0;
    line-height: 1.55;
  }
  .how {
    background: none;
    border: 0;
    padding: 0;
    font: inherit;
    font-size: 12px;
    color: var(--t2);
    cursor: pointer;
    text-decoration: underline;
  }
  .steps {
    margin: 4px 0 0;
    padding-left: 20px;
    font-size: 13px;
    line-height: 1.7;
    color: var(--t2);
  }
</style>
