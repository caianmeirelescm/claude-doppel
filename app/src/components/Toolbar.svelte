<script lang="ts">
  import { useStore } from "../lib/store.svelte";
  import { strings } from "../lib/strings";
  import Icon from "./Icon.svelte";

  const store = useStore();
  const t = strings.header;

  let menuOpen = $state(false);
  let menuRoot: HTMLDivElement;

  const subtitle = $derived(
    store.status?.base
      ? store.outdated.length > 0
        ? t.claudeBehind(store.status.base.version, store.outdated.length)
        : t.claudeInstalled(store.status.base.version)
      : "",
  );
  const newDisabled = $derived(!store.canCreate);
  const newTip = $derived(
    !store.status?.base
      ? t.missingTooltip
      : store.needsSigning
        ? t.signingTooltip
        : store.limitReached
          ? t.limitTooltip(store.count, store.max)
          : store.busy
            ? strings.card.busyTooltip
            : undefined,
  );

  /** With shortcuts there is nothing to import, so the menu is only there to restore. */
  const hasMenu = $derived(!store.shortcut || store.kept.length > 0);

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

<header class="toolbar" data-tauri-drag-region>
  <div class="title-block" data-tauri-drag-region>
    <div class="title-text" data-tauri-drag-region>
      <h1 data-tauri-drag-region>{strings.nav.instances}</h1>
      {#if subtitle}<p class="subtitle" data-tauri-drag-region>
          {subtitle}
        </p>{/if}
    </div>
    <span class="count" class:full={store.limitReached} title={newTip}>
      {t.counter(store.count, store.max)}
    </span>
  </div>
  <div class="tools" data-tauri-drag-region>
    {#if store.outdated.length > 0}
      <button
        type="button"
        class="tool collapsible"
        aria-label={t.updateAllCount(store.outdated.length)}
        title={t.updateAllCount(store.outdated.length)}
        disabled={!store.canBuild}
        onclick={() => store.rebuildAll()}
      >
        <Icon name="refresh" size={14} /><span class="tool-text">
          {t.updateAll}
        </span><span class="tool-badge" aria-hidden="true">
          {store.outdated.length}
        </span>
      </button>
    {/if}
    <div
      class="split"
      class:single={!hasMenu}
      bind:this={menuRoot}
      onkeydown={onMenuKey}
      role="presentation"
    >
      <button
        type="button"
        class="tool tool-prominent main"
        disabled={newDisabled}
        aria-describedby={newTip ? "new-tip" : undefined}
        title={newTip}
        onclick={() => (store.dialog = { type: "form", mode: "create" })}
      >
        <Icon name="plus" size={14} />{t.newInstance}
      </button>
      {#if hasMenu}
        <button
          type="button"
          class="tool tool-prominent more"
          aria-label={t.newMenu}
          aria-haspopup="menu"
          aria-expanded={menuOpen}
          title={store.needsSigning ? t.signingTooltip : undefined}
          disabled={!store.canBuild}
          onclick={() => (menuOpen = !menuOpen)}
        >
          <Icon name="chevron-down" size={14} />
        </button>
      {/if}
      {#if menuOpen}
        <div class="menu popover" role="menu">
          {#if !store.shortcut}
            <button
              type="button"
              role="menuitem"
              class="menu-item"
              onclick={() => {
                menuOpen = false;
                void store.startImport();
              }}
            >
              {t.importCopy}
            </button>
          {/if}
          {#if store.kept.length > 0}
            <button
              type="button"
              role="menuitem"
              class="menu-item"
              onclick={() => {
                menuOpen = false;
                store.openRestore();
              }}
            >
              {t.restoreDeleted}
            </button>
          {/if}
        </div>
      {/if}
    </div>
  </div>
  {#if newTip}<span id="new-tip" class="sr-only">{newTip}</span>{/if}
</header>

<style>
  .split.single .main {
    border-radius: var(--radius-pill);
    padding-right: 13px;
  }
  .menu {
    position: absolute;
    right: 0;
    top: calc(100% + 6px);
    z-index: 20;
    min-width: 220px;
    padding: 6px;
  }
  .menu-item {
    display: block;
    width: 100%;
    text-align: left;
    padding: 5px 10px;
    border: 0;
    border-radius: 6px;
    background: transparent;
    cursor: pointer;
  }
</style>
