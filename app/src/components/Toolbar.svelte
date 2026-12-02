<script lang="ts">
  import { useStore } from "../lib/store.svelte";
  import { strings } from "../lib/strings";
  import Icon from "./Icon.svelte";

  const store = useStore();
  const t = strings.header;

  let menuOpen = $state(false);
  let menuRoot: HTMLDivElement;

  const newDisabled = $derived(!store.canCreate);
  const newTip = $derived(
    !store.status?.base
      ? t.missingTooltip
      : store.limitReached
        ? t.limitTooltip(store.count, store.max)
        : store.busy
          ? strings.card.busyTooltip
          : undefined,
  );

  function closeOnOutside(event: MouseEvent) {
    if (menuOpen && !menuRoot.contains(event.target as Node)) menuOpen = false;
  }

  function onMenuKey(event: KeyboardEvent) {
    if (event.key === "Escape" && menuOpen) {
      event.stopPropagation();
      menuOpen = false;
      menuRoot.querySelector<HTMLElement>("button.more")?.focus();
    }
  }
</script>

<svelte:window onmousedown={closeOnOutside} />

<div class="toolbar">
  <div class="heading">
    <h1>{strings.nav.instances}</h1>
    <span class="count" class:full={store.limitReached} title={newTip}>
      {t.counter(store.count, store.max)}
    </span>
  </div>
  <div class="tools">
    {#if store.outdated.length > 0}
      <button
        type="button"
        class="btn"
        disabled={!store.canBuild}
        onclick={() => store.rebuildAll()}
      >
        <Icon name="refresh" size={14} />{t.updateAllCount(
          store.outdated.length,
        )}
      </button>
    {/if}
    <div
      class="split"
      bind:this={menuRoot}
      onkeydown={onMenuKey}
      role="presentation"
    >
      <button
        type="button"
        class="btn btn-primary main"
        disabled={newDisabled}
        aria-describedby={newTip ? "new-tip" : undefined}
        title={newTip}
        onclick={() => (store.dialog = { type: "form", mode: "create" })}
      >
        <Icon name="plus" size={14} />{t.newInstance}
      </button>
      <button
        type="button"
        class="btn btn-primary more"
        aria-label={t.newMenu}
        aria-haspopup="menu"
        aria-expanded={menuOpen}
        disabled={!store.canBuild}
        onclick={() => (menuOpen = !menuOpen)}
      >
        <Icon name="chevron-down" size={14} />
      </button>
      {#if menuOpen}
        <div class="menu panel" role="menu">
          <button
            type="button"
            role="menuitem"
            class="item"
            onclick={() => {
              menuOpen = false;
              void store.startImport();
            }}
          >
            {t.importCopy}
          </button>
        </div>
      {/if}
    </div>
  </div>
  {#if newTip}<span id="new-tip" class="sr-only">{newTip}</span>{/if}
</div>

<style>
  .toolbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
    padding: 16px 20px 12px;
  }
  .heading {
    display: flex;
    align-items: baseline;
    gap: 10px;
  }
  .count {
    padding: 0 8px;
    border-radius: 999px;
    background: var(--surface-hover);
    color: var(--text-2);
    font-size: 12px;
    font-variant-numeric: tabular-nums;
  }
  .count.full {
    background: var(--warn-soft);
    color: var(--warn-text);
  }
  .tools {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .split {
    position: relative;
    display: inline-flex;
  }
  .split .main {
    border-top-right-radius: 0;
    border-bottom-right-radius: 0;
  }
  .split .more {
    border-top-left-radius: 0;
    border-bottom-left-radius: 0;
    border-left-color: color-mix(
      in srgb,
      var(--accent-contrast) 30%,
      transparent
    );
    padding: 4px 6px;
  }
  .menu {
    position: absolute;
    right: 0;
    top: calc(100% + 6px);
    z-index: 20;
    min-width: 220px;
    padding: 4px;
    box-shadow: var(--shadow-2);
  }
  .item {
    display: block;
    width: 100%;
    text-align: left;
    padding: 6px 10px;
    border: 0;
    border-radius: 6px;
    background: transparent;
    cursor: pointer;
  }
  .item:hover,
  .item:focus-visible {
    background: var(--accent-soft);
    color: var(--accent-text);
  }
</style>
