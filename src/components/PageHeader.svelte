<script lang="ts">
  import type { Snippet } from 'svelte';
  let { kicker, title, children }: { kicker: string; title: string; children?: Snippet } = $props();
</script>

<header class="hero">
  <div>
    <div class="k">{kicker}</div>
    <h1 class="dots">{title}</h1>
  </div>
  {#if children}<div class="side">{@render children()}</div>{/if}
</header>

<style>
  .hero {
    display: flex;
    align-items: flex-end;
    justify-content: space-between;
    margin-bottom: 28px;
    gap: 24px;
  }
  h1 {
    font-size: 48px;
    line-height: 0.95;
    margin-top: 10px;
    font-weight: 900;
  }
  .side {
    display: flex;
    gap: 10px;
    align-items: center;
  }
</style>
