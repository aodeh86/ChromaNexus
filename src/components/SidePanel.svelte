<script lang="ts">
  import type { Snippet } from 'svelte';
  let { children }: { children: Snippet } = $props();
</script>

<aside class="panel">
  {@render children()}
</aside>

<style>
  .panel {
    width: var(--aside-w);
    border-left: 1px solid var(--hair);
    background: var(--panel);
    backdrop-filter: blur(20px);
    padding: 30px 28px;
    display: flex;
    flex-direction: column;
    gap: 30px;
    position: relative;
    overflow-y: auto;
    overflow-x: hidden;
  }
</style>
