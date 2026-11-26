<script lang="ts">
  import { backendLabel } from '../lib/leds';
  import { statusHint, statusKind, statusReason, statusStore, statusText } from '../lib/stores/status.svelte';

  interface Props {
    /** compact: nav footer lines. full: settings rows with reason text. */
    variant?: 'compact' | 'full';
    only?: string;
  }
  let { variant = 'compact', only }: Props = $props();

  const rows = $derived(statusStore.items.filter((i) => !only || i.id === only));

  const HINTS: Record<string, string> = {
    InstallOpenRgb: 'Install OpenRGB to control motherboard, RAM, GPU and most peripherals.',
    StartOpenRgbServer: 'Start the OpenRGB SDK server (Settings > SDK Server) or allow Chroma Nexus to launch it.',
    EnableDynamicLighting: 'Turn on Dynamic Lighting in Windows Settings > Personalization.',
    MakeAmbientController: 'Set Chroma Nexus as the background light controller in Windows Dynamic Lighting settings.'
  };
</script>

{#if variant === 'compact'}
  <div class="compact">
    {#each rows as r (r.id)}
      <div>{backendLabel(r.id)} &middot; <b class={statusKind(r.status)}>{statusText(r.status)}</b></div>
    {/each}
  </div>
{:else}
  <div class="full">
    {#each rows as r (r.id)}
      {@const kind = statusKind(r.status)}
      {@const hint = statusHint(r.status)}
      <div class="line">
        <i class={kind}></i>
        <div>
          <div class="nm">{backendLabel(r.id)} <span class="st {kind}">{statusText(r.status)}</span></div>
          {#if statusReason(r.status)}<div class="sub">{statusReason(r.status)}</div>{/if}
          {#if hint}<div class="sub">{HINTS[hint]}</div>{/if}
        </div>
      </div>
    {/each}
  </div>
{/if}

<style>
  .compact {
    font-size: 11px;
    color: var(--t3);
    line-height: 1.7;
  }
  .compact b {
    color: var(--t2);
    font-weight: 500;
  }
  .compact b.unavailable {
    color: var(--t3);
  }
  .full {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .line {
    display: grid;
    grid-template-columns: 8px 1fr;
    gap: 12px;
    align-items: start;
  }
  i {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    margin-top: 6px;
    background: var(--t3);
  }
  i.connected {
    background: var(--c);
    box-shadow: 0 0 8px var(--c);
  }
  i.connecting {
    background: var(--t2);
  }
  .nm {
    font-size: 14px;
    font-weight: 500;
  }
  .st {
    font-size: 12px;
    color: var(--t3);
    font-weight: 400;
    margin-left: 6px;
  }
</style>
