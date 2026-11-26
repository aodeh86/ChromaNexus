<script lang="ts">
  interface Props {
    modes: Array<{ index: number; name: string }>;
    active: number | null;
    onselect: (index: number) => void;
  }
  let { modes, active, onselect }: Props = $props();

  const cols = $derived(Math.min(4, Math.max(1, modes.length)));
</script>

<div class="seg" role="radiogroup" aria-label="Mode" style:--cols={cols}>
  {#each modes as m (m.index)}
    <button
      type="button"
      role="radio"
      aria-checked={active === m.index}
      class:on={active === m.index}
      onclick={() => onselect(m.index)}
    >
      {m.name}
    </button>
  {/each}
</div>

<style>
  .seg {
    display: grid;
    grid-template-columns: repeat(var(--cols), minmax(0, 1fr));
    gap: 2px;
    background: var(--fill-2);
    border-radius: var(--r-md);
    padding: 4px;
  }
  button {
    text-align: center;
    font-size: 13px;
    padding: 9px 4px;
    color: var(--t2);
    border-radius: var(--r-sm);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    transition:
      background 0.15s,
      color 0.15s;
  }
  button:hover:not(.on) {
    color: var(--t1);
  }
  button.on {
    background: var(--s2);
    color: var(--t1);
    box-shadow: 0 1px 0 #ffffff14 inset;
  }
</style>
