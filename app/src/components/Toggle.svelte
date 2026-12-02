<script lang="ts">
  let {
    checked = $bindable(false),
    label,
    hint,
    disabled = false,
    onchange,
  }: {
    checked?: boolean;
    label: string;
    hint?: string;
    disabled?: boolean;
    onchange?: (checked: boolean) => void;
  } = $props();

  const uid = $props.id();
</script>

<div class="toggle-row">
  <div class="toggle-text">
    <span class="label" id="{uid}-label">{label}</span>
    {#if hint}<span class="hint" id="{uid}-hint">{hint}</span>{/if}
  </div>
  <button
    type="button"
    role="switch"
    class="switch"
    aria-checked={checked}
    aria-labelledby="{uid}-label"
    aria-describedby={hint ? `${uid}-hint` : undefined}
    {disabled}
    onclick={() => {
      checked = !checked;
      onchange?.(checked);
    }}
  >
    <span class="knob"></span>
  </button>
</div>

<style>
  .toggle-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
  }
  .toggle-text {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .switch {
    flex: none;
    position: relative;
    width: 38px;
    height: 22px;
    border-radius: 11px;
    border: 0;
    background: var(--toggle-off);
    box-shadow: inset 0 0 0 0.5px var(--border);
    cursor: pointer;
    padding: 0;
    transition: background 0.15s;
  }
  .switch[aria-checked="true"] {
    background: var(--accent);
    box-shadow: inset 0 0 0 0.5px rgba(0, 0, 0, 0.2);
  }
  .switch:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }
  .knob {
    position: absolute;
    top: 2px;
    left: 2px;
    width: 18px;
    height: 18px;
    border-radius: 50%;
    background: #fff;
    box-shadow: 0 1px 3px rgba(0, 0, 0, 0.3);
    transition: transform 0.15s;
  }
  .switch[aria-checked="true"] .knob {
    transform: translateX(16px);
  }
</style>
