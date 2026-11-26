<script lang="ts">
  interface Props {
    checked: boolean;
    onchange: (v: boolean) => void;
    disabled?: boolean;
    label: string;
  }
  let { checked, onchange, disabled = false, label }: Props = $props();
</script>

<button
  type="button"
  class="sw"
  class:on={checked}
  role="switch"
  aria-checked={checked}
  aria-label={label}
  {disabled}
  onclick={(e) => {
    e.stopPropagation();
    onchange(!checked);
  }}
></button>

<style>
  .sw {
    width: 40px;
    height: 24px;
    flex: none;
    border-radius: 12px;
    background: var(--fill-4);
    position: relative;
    transition: background 0.2s;
  }
  .sw::after {
    content: '';
    position: absolute;
    top: 3px;
    left: 3px;
    width: 18px;
    height: 18px;
    border-radius: 50%;
    background: #71717a;
    transition:
      left 0.2s var(--ease),
      background 0.2s;
  }
  .sw.on {
    background: var(--t1);
  }
  .sw.on::after {
    left: 19px;
    background: var(--bg);
  }
  .sw:disabled {
    opacity: 0.4;
  }
</style>
