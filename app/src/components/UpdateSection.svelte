<script lang="ts">
  // "Doppel for Claude" at the top of Settings: is a newer Doppel released, install it, and whether to look when the
  // app opens (also reached from "Check for Updates…" in the macOS app menu). The backend downloads only what the button asks for; see `src-tauri/src/updater.rs`.
  import * as api from "../lib/api";
  import { useStore } from "../lib/store.svelte";
  import { strings } from "../lib/strings";
  import Icon from "./Icon.svelte";
  import Toggle from "./Toggle.svelte";

  const store = useStore();
  const t = strings.update;
  const uid = $props.id();

  let autoError = $state<string | null>(null);

  const found = $derived(store.update);
  const phase = $derived(store.updatePhase);
  const canInstall = $derived(
    found?.available === true && found.install === "automatic",
  );

  async function setAuto(on: boolean) {
    autoError = await store.setSetting("check-app-updates", on);
    if (autoError && store.settings) store.settings.check_app_updates = !on;
  }

  function openRelease(event?: MouseEvent) {
    event?.preventDefault();
    if (found) void api.openUrl(found.release_url);
  }
</script>

<section
  class="panel section updates"
  aria-labelledby="{uid}-title"
  data-available={found?.available ?? false}
>
  <h2 id="{uid}-title">{t.title}</h2>

  <div class="status-line" role="status" aria-live="polite">
    {#if phase}
      <span class="spinner" aria-hidden="true"></span>
      <span>{t.phase[phase]}</span>
    {:else if store.updateChecking}
      <span class="spinner" aria-hidden="true"></span>
      <span>{t.checking}</span>
    {:else if found?.available}
      <span class="dot" aria-hidden="true"></span>
      <span>{t.available(found.latest_version, found.current_version)}</span>
    {:else if found}
      <Icon name="check" size={14} />
      <span>{t.upToDate(found.current_version)}</span>
    {/if}
  </div>

  {#if found?.available && !phase}
    {#if canInstall}
      <p class="muted small">{t.restartNote}</p>
    {:else if found.reason}
      <p class="muted small">{t.manualNote} {found.reason}</p>
    {/if}
  {/if}

  <div class="buttons">
    {#if canInstall && found}
      <button
        type="button"
        class="btn btn-primary"
        disabled={phase !== null || store.busy}
        onclick={() => store.installUpdate()}
      >
        <Icon name="refresh" size={14} />{t.install(found.latest_version)}
      </button>
    {/if}
    {#if found?.available && !canInstall}
      <button
        type="button"
        class="btn btn-primary"
        onclick={() => openRelease()}
      >
        {t.openRelease}
      </button>
    {/if}
    <button
      type="button"
      class="btn"
      disabled={store.updateChecking || phase !== null}
      onclick={() => store.checkForUpdate()}
    >
      {t.check}
    </button>
    {#if found?.available && canInstall}
      <a href={found.release_url} class="notes" onclick={openRelease}>
        {t.notes}
      </a>
    {/if}
  </div>

  {#if store.updateError}
    <p class="error-text" role="alert">{store.updateError}</p>
  {/if}

  <Toggle
    checked={store.settings?.check_app_updates ?? true}
    label={t.auto}
    hint={t.autoHint}
    disabled={!store.settings}
    onchange={setAuto}
  />
  {#if autoError}<p class="error-text" role="alert">{autoError}</p>{/if}
</section>

<style>
  .section {
    padding: 16px 18px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .status-line {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 20px;
  }
  .status-line .dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--accent);
    flex: none;
  }
  .buttons {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }
  .notes {
    margin-left: 4px;
  }
</style>
