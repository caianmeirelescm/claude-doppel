<script lang="ts">
  import { onMount, type Snippet } from "svelte";

  import { strings } from "../lib/strings";
  import Icon from "./Icon.svelte";

  let {
    title,
    onclose,
    dismissible = true,
    width = 480,
    children,
  }: {
    title: string;
    onclose: () => void;
    /** `false` while something runs: Esc, the backdrop and the close button do nothing. */
    dismissible?: boolean;
    width?: number;
    children: Snippet;
  } = $props();

  const uid = $props.id();
  let dialog: HTMLDivElement;

  const FOCUSABLE =
    'a[href], button:not(:disabled), input:not(:disabled), select:not(:disabled), textarea:not(:disabled), [tabindex]:not([tabindex="-1"])';

  // Elements inside a closed <details> cannot take focus (the summary can).
  const visible = (el: HTMLElement): boolean => {
    const details = el.closest("details");
    return (
      !details ||
      details.open ||
      (el.tagName === "SUMMARY" && el.parentElement === details)
    );
  };

  const focusables = (): HTMLElement[] =>
    [...dialog.querySelectorAll<HTMLElement>(FOCUSABLE)].filter(visible);

  onMount(() => {
    const previous = document.activeElement as HTMLElement | null;
    const first =
      dialog.querySelector<HTMLElement>("[data-autofocus]:not(:disabled)") ??
      focusables().find((el) => !el.classList.contains("close")) ??
      dialog;
    first.focus();
    return () => previous?.focus?.();
  });

  function onkeydown(event: KeyboardEvent) {
    if (event.key === "Escape" && dismissible) {
      event.stopPropagation();
      event.preventDefault();
      onclose();
    } else if (event.key === "Tab") {
      const items = focusables();
      if (items.length === 0) {
        event.preventDefault();
        return;
      }
      const first = items[0];
      const last = items[items.length - 1];
      const active = document.activeElement;
      if (event.shiftKey && (active === first || active === dialog)) {
        event.preventDefault();
        last.focus();
      } else if (!event.shiftKey && active === last) {
        event.preventDefault();
        first.focus();
      }
    }
  }
</script>

<svelte:window {onkeydown} />

<div
  class="backdrop"
  role="presentation"
  onmousedown={(event) => {
    if (event.target === event.currentTarget && dismissible) onclose();
  }}
>
  <div
    bind:this={dialog}
    class="dialog"
    role="dialog"
    aria-modal="true"
    aria-labelledby="{uid}-title"
    tabindex="-1"
    style:max-width="{width}px"
  >
    <header class="dialog-head">
      <h2 id="{uid}-title">{title}</h2>
      <button
        type="button"
        class="btn btn-quiet btn-icon close"
        aria-label={strings.common.close}
        disabled={!dismissible}
        onclick={onclose}
      >
        <Icon name="x" />
      </button>
    </header>
    <div class="dialog-content">
      {@render children()}
    </div>
  </div>
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 100;
    display: flex;
    align-items: flex-start;
    justify-content: center;
    padding: 6vh 16px 16px;
    background: var(--overlay);
    animation: fade 0.15s ease-out;
  }
  .dialog {
    display: flex;
    flex-direction: column;
    width: 100%;
    max-height: 100%;
    background: var(--surface);
    border: 1px solid var(--border-strong);
    border-radius: 14px;
    box-shadow: var(--shadow-modal);
    animation: drop 0.2s ease-out;
    outline: none;
  }
  .dialog-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 16px 16px 4px 20px;
  }
  .dialog-content {
    display: flex;
    flex-direction: column;
    min-height: 0;
    flex: 1;
  }
  @keyframes fade {
    from {
      opacity: 0;
    }
  }
  @keyframes drop {
    from {
      opacity: 0;
      transform: translateY(-10px) scale(0.985);
    }
  }
</style>
