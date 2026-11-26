<script lang="ts">
  import { windowAction } from '../lib/platform';
</script>

<div class="wc">
  <button type="button" aria-label="Minimize" title="Minimize" onclick={() => windowAction('minimize')}>
    <svg viewBox="0 0 12 12" width="12" height="12"><path d="M2 6h8" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" /></svg>
  </button>
  <button type="button" class="x" aria-label="Hide to tray" title="Hide to tray" onclick={() => windowAction('hide')}>
    <svg viewBox="0 0 12 12" width="12" height="12"><path d="M2.5 2.5l7 7M9.5 2.5l-7 7" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" /></svg>
  </button>
</div>

<style>
  .wc {
    position: absolute;
    top: 10px;
    right: 12px;
    z-index: 30;
    display: flex;
    gap: 2px;
  }
  button {
    width: 30px;
    height: 26px;
    border-radius: 8px;
    display: grid;
    place-items: center;
    color: var(--t3);
    transition:
      background 0.15s,
      color 0.15s;
  }
  button:hover {
    background: var(--fill-4);
    color: var(--t1);
  }
  .x:hover {
    background: #ff3b3030;
    color: var(--red);
  }
</style>
