<script lang="ts">
  import { TABS, type TabKey } from '../lib/scenes';

  interface Props {
    active: TabKey;
    counts: Record<TabKey, number>;
    onselect: (t: TabKey) => void;
  }
  let { active, counts, onselect }: Props = $props();
</script>

<div class="tabs" role="tablist" aria-label="Scene categories">
  {#each TABS as t (t.key)}
    <button type="button" role="tab" class="tab" class:on={active === t.key} aria-selected={active === t.key} onclick={() => onselect(t.key)}>
      {t.label}<b>{counts[t.key]}</b>
    </button>
  {/each}
</div>

<style>
  .tabs {
    display: flex;
    gap: 4px;
    flex-wrap: wrap;
  }
  .tab {
    font-size: 12.5px;
    padding: 7px 10px;
    border-radius: 999px;
    color: var(--t2);
    border: 1px solid var(--hair);
    white-space: nowrap;
    transition:
      background 0.2s,
      color 0.2s;
  }
  .tab:hover:not(.on) {
    background: var(--fill-2);
    color: var(--t1);
  }
  .tab.on {
    background: var(--t1);
    color: #000;
    border-color: var(--t1);
    font-weight: 600;
  }
  b {
    font-weight: 500;
    color: var(--t3);
    margin-left: 5px;
    font-size: 11px;
  }
  .on b {
    color: #0008;
  }
</style>
