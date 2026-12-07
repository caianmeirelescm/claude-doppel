<script lang="ts">
  import * as api from "../lib/api";
  import { errorText, useStore } from "../lib/store.svelte";
  import { PRODUCT, strings } from "../lib/strings";
  import Icon from "./Icon.svelte";
  import UpdateSection from "./UpdateSection.svelte";

  const store = useStore();
  const t = strings.welcome;

  let checking = $state(false);
  let picking = $state(false);
  let message = $state<string | null>(null);
  let failure = $state<string | null>(null);

  // Settings is out of reach here, so a newer Doppel (or a check asked from the app menu) is shown below.
  const showUpdates = $derived(
    !store.unsupported && (store.updateAvailable || store.updateRequested),
  );

  async function download() {
    failure = null;
    try {
      await api.openDownloadPage();
    } catch (e) {
      failure = errorText(api.toApiError(e));
    }
  }

  async function elsewhere() {
    failure = null;
    message = null;
    picking = true;
    try {
      const path = await api.pickClaudeAppPath();
      if (!path) return;
      await api.pickBaseApp(path);
      await store.refreshStatus();
    } catch (e) {
      failure = errorText(api.toApiError(e));
    } finally {
      picking = false;
    }
  }

  async function checkAgain() {
    failure = null;
    message = null;
    checking = true;
    try {
      const found = await store.checkAgain();
      if (!found) message = t.stillMissing;
    } catch (e) {
      failure = errorText(api.toApiError(e));
    } finally {
      checking = false;
    }
  }
</script>

<main class="welcome screen">
  <div class="drag-strip" data-tauri-drag-region></div>
  <div class="stack">
    <div class="card panel">
      <img class="logo" src="/doppel.png" alt="" width="96" height="96" />
      {#if store.unsupported}
        <h1>{t.unsupportedTitle}</h1>
        <p class="lead">{t.unsupported}</p>
      {:else}
        <h1>{t.title}</h1>
        <p class="lead">{t.lead}</p>
        <p class="muted">{t.needs}</p>

        {#if store.status?.base_error}
          <p class="alert alert-warn" role="alert">
            <Icon name="alert" />
            <span>{store.status.base_error}</span>
          </p>
        {/if}

        <div class="actions">
          <button
            type="button"
            class="btn btn-primary btn-lg"
            onclick={download}
          >
            <Icon name="download" />{t.download}
          </button>
          {#if !store.shortcut}
            <button
              type="button"
              class="btn btn-lg"
              onclick={elsewhere}
              disabled={picking}
            >
              {t.elsewhere}
            </button>
          {/if}
        </div>

        {#if failure}
          <p class="alert alert-error" role="alert">
            <Icon name="alert" />
            <span>{failure}</span>
          </p>
        {/if}

        <div class="again">
          <button
            type="button"
            class="btn btn-quiet"
            onclick={checkAgain}
            disabled={checking}
          >
            <Icon name="refresh" size={14} />{checking
              ? t.checking
              : t.checkAgain}
          </button>
          <p class="small muted" role="status">{message ?? t.waiting}</p>
        </div>

        {#if !showUpdates}
          <!-- Windows has no app menu: this is the only way to check here when checks at start are off. -->
          <button
            type="button"
            class="btn btn-quiet"
            disabled={store.updateChecking}
            onclick={() => store.checkForUpdate()}
          >
            {strings.update.checkFromWelcome}
          </button>
        {/if}
      {/if}
      <p class="small muted brand">{PRODUCT}</p>
    </div>
    {#if showUpdates}
      <UpdateSection />
    {/if}
  </div>
</main>

<style>
  .welcome {
    display: grid;
    place-items: center;
    padding: 24px;
    overflow-y: auto;
  }
  .stack {
    width: 100%;
    max-width: 520px;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .card {
    width: 100%;
    padding: 32px 36px 24px;
    display: flex;
    flex-direction: column;
    align-items: center;
    text-align: center;
    gap: 12px;
  }
  .logo {
    border-radius: 22%;
    margin-bottom: 4px;
  }
  .lead {
    font-size: 14px;
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 10px;
    margin-top: 10px;
  }
  .again {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 2px;
    margin-top: 6px;
  }
  .brand {
    margin-top: 10px;
  }
  .alert {
    text-align: left;
    width: 100%;
  }
</style>
