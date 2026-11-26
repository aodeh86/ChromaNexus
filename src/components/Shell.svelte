<script lang="ts">
  import type { Snippet } from 'svelte';
  import Nav from './Nav.svelte';
  import Toasts from './Toasts.svelte';
  import UpdateBanner from './UpdateBanner.svelte';
  import WindowControls from './WindowControls.svelte';

  let { children }: { children: Snippet } = $props();
</script>

<div class="win">
  <div class="amb" aria-hidden="true"></div>
  <div class="drag" data-tauri-drag-region></div>
  <Nav />
  {@render children()}
  <WindowControls />
  <UpdateBanner />
  <Toasts />
</div>

<style>
  .win {
    position: relative;
    width: 100%;
    height: 100%;
    display: grid;
    grid-template-columns: var(--nav-w) minmax(0, 1fr) auto;
    background: var(--bg);
    border: 1px solid var(--hair);
    overflow: hidden;
  }
  /* Ambient light from the user's actual color. Static, no animation loop. */
  .amb {
    position: absolute;
    width: 900px;
    height: 560px;
    left: 100px;
    top: -330px;
    border-radius: 50%;
    background: var(--c);
    opacity: 0.2;
    filter: blur(90px);
    pointer-events: none;
    transition: background-color 0.5s ease;
  }
  .drag {
    position: absolute;
    inset: 0 0 auto 0;
    height: 30px;
    z-index: 20;
  }
</style>
