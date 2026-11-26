<script lang="ts">
  import type { EffectInfo, LookType } from '../lib/effects';
  import { groupLooks, visibleLooks } from '../lib/scenes';

  interface Props {
    types: LookType[];
    catalog: EffectInfo[];
    current: string | null;
    onpick: (key: string) => void;
  }
  let { types, catalog, current, onpick }: Props = $props();
  let more = $state(false);

  const shown = $derived(visibleLooks(types, current));
  const groups = $derived(groupLooks(types, catalog));
</script>

{#if more}
  <div class="groups" aria-label="All animations">
    {#each groups as g (g.key)}
      <div class="g">
        <div class="gl">{g.label}</div>
        <div class="chips" role="group" aria-label={g.label}>
          {#each g.looks as t (t.key)}
            <button type="button" class="chip" class:on={current === t.key} aria-pressed={current === t.key} onclick={() => onpick(t.key)}>{t.label}</button>
          {/each}
        </div>
      </div>
    {/each}
  </div>
  <button type="button" class="chip more" onclick={() => (more = false)}>Fewer</button>
{:else}
  <div class="chips" role="group" aria-label="Animation">
    {#each shown as t (t.key)}
      <button type="button" class="chip" class:on={current === t.key} aria-pressed={current === t.key} onclick={() => onpick(t.key)}>{t.label}</button>
    {/each}
    <button type="button" class="chip more" aria-expanded="false" onclick={() => (more = true)}>More&hellip;</button>
  </div>
{/if}

<style>
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .groups {
    display: flex;
    flex-direction: column;
    gap: 12px;
    max-height: 260px;
    overflow-y: auto;
    margin-bottom: 8px;
  }
  .gl {
    font-size: 10px;
    letter-spacing: 0.14em;
    text-transform: uppercase;
    color: var(--t3);
    margin-bottom: 6px;
  }
  .chip {
    font-size: 12px;
    padding: 6px 10px;
    border-radius: 999px;
    border: 1px solid var(--hair);
    color: var(--t2);
    white-space: nowrap;
  }
  .chip:hover:not(.on) {
    background: var(--fill-2);
  }
  .chip.on {
    border-color: var(--t1);
    color: var(--t1);
    background: var(--fill-3);
  }
  .more {
    color: var(--t3);
  }
</style>
