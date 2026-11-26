<script lang="ts">
  import { ui } from '../lib/stores/ui.svelte';
</script>

<div class="toasts" aria-live="polite">
  {#each ui.toasts as t (t.id)}
    <button type="button" class="toast" class:err={t.kind === 'error'} onclick={() => ui.dismiss(t.id)}>{t.text}</button>
  {/each}
</div>

<style>
  .toasts {
    position: absolute;
    left: 50%;
    bottom: 22px;
    transform: translateX(-50%);
    display: flex;
    flex-direction: column;
    gap: 8px;
    align-items: center;
    z-index: 40;
    pointer-events: none;
  }
  .toast {
    pointer-events: auto;
    padding: 11px 18px;
    border-radius: var(--r-md);
    background: var(--s2);
    border: 1px solid var(--hair2);
    font-size: 13px;
    color: var(--t1);
    box-shadow: 0 12px 40px #000a;
    max-width: 520px;
  }
  .toast.err {
    border-color: #ff3b3055;
  }
</style>
