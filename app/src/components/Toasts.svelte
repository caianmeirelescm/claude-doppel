<script lang="ts">
  import { useStore } from "../lib/store.svelte";
  import { strings } from "../lib/strings";
  import Icon from "./Icon.svelte";

  const store = useStore();
</script>

<div class="toasts" aria-live="polite" role="status">
  {#each store.toasts as toast (toast.id)}
    <div class="toast {toast.kind}">
      <Icon name={toast.kind === "info" ? "check" : "alert"} />
      <span class="text">{toast.text}</span>
      <button
        type="button"
        class="btn btn-quiet btn-icon"
        aria-label={strings.common.dismiss}
        onclick={() => store.dismissToast(toast.id)}
      >
        <Icon name="x" size={14} />
      </button>
    </div>
  {/each}
</div>

<style>
  .toasts {
    position: fixed;
    right: 16px;
    bottom: 16px;
    z-index: 200;
    display: flex;
    flex-direction: column;
    gap: 8px;
    max-width: min(380px, calc(100vw - 32px));
    pointer-events: none;
  }
  .toast {
    pointer-events: auto;
    display: flex;
    align-items: flex-start;
    gap: 8px;
    padding: 8px 6px 8px 12px;
    background: var(--surface);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius);
    box-shadow: var(--shadow-2);
    animation: rise 0.18s ease-out;
  }
  .toast :global(svg) {
    margin-top: 2px;
    flex: none;
  }
  .toast.info :global(svg) {
    color: var(--ok);
  }
  .toast.warn :global(svg) {
    color: var(--warn);
  }
  .toast.error :global(svg) {
    color: var(--danger);
  }
  .text {
    flex: 1;
    min-width: 0;
    padding-top: 1px;
  }
  @keyframes rise {
    from {
      opacity: 0;
      transform: translateY(6px);
    }
  }
</style>
