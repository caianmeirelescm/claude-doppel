<script lang="ts">
  import { onMount } from "svelte";

  import AboutPage from "./components/AboutPage.svelte";
  import Banner from "./components/Banner.svelte";
  import DeleteDialog from "./components/DeleteDialog.svelte";
  import ImportDialog from "./components/ImportDialog.svelte";
  import InstanceForm from "./components/InstanceForm.svelte";
  import InstanceGrid from "./components/InstanceGrid.svelte";
  import LoginDialog from "./components/LoginDialog.svelte";
  import SettingsPage from "./components/SettingsPage.svelte";
  import Toasts from "./components/Toasts.svelte";
  import Toolbar from "./components/Toolbar.svelte";
  import Welcome from "./components/Welcome.svelte";
  import { AppStore, provideStore, type View } from "./lib/store.svelte";
  import { PRODUCT, strings } from "./lib/strings";

  const store = provideStore(new AppStore());

  onMount(() => {
    void store.init();
    return () => store.dispose();
  });

  const tabs: { id: View; label: string }[] = [
    { id: "instances", label: strings.nav.instances },
    { id: "settings", label: strings.nav.settings },
    { id: "about", label: strings.nav.about },
  ];

  function closeDialog() {
    store.dialog = null;
  }
</script>

{#if store.loading && !store.status}
  <div class="center muted" role="status">
    <span class="spinner" aria-hidden="true"></span>&nbsp;{strings.common
      .loading}
  </div>
{:else if !store.status}
  <div class="center">
    <div class="panel failure">
      <p class="alert alert-error" role="alert">
        {store.loadError ?? strings.common.unexpected}
      </p>
      <button
        type="button"
        class="btn btn-primary"
        onclick={() => store.load()}
      >
        {strings.common.retry}
      </button>
    </div>
  </div>
{:else if store.showWelcome}
  <Welcome />
{:else}
  <div class="shell">
    <header class="topbar">
      <div class="brand">
        <img src="/doppel.png" alt="" width="26" height="26" />
        <span>{PRODUCT}</span>
      </div>
      <nav aria-label={strings.nav.main} class="tabs">
        {#each tabs as tab (tab.id)}
          <button
            type="button"
            class="tab"
            aria-current={store.view === tab.id ? "page" : undefined}
            onclick={() => (store.view = tab.id)}
          >
            {tab.label}
          </button>
        {/each}
      </nav>
    </header>

    {#if store.claudeMissing}
      <Banner />
    {/if}

    <main class="view">
      {#if store.view === "instances"}
        <Toolbar />
        {#if store.loadError}
          <p class="alert alert-error loaderr" role="alert">
            {store.loadError}
          </p>
        {/if}
        <InstanceGrid />
      {:else if store.view === "settings"}
        <SettingsPage />
      {:else}
        <AboutPage />
      {/if}
    </main>
  </div>

  {#if store.dialog}
    {@const dialog = store.dialog}
    {#if dialog.type === "form"}
      <InstanceForm
        mode={dialog.mode}
        instance={dialog.mode === "edit" ? dialog.instance : undefined}
        onclose={closeDialog}
      />
    {:else if dialog.type === "delete"}
      <DeleteDialog
        instance={dialog.instance}
        oncancel={closeDialog}
        onconfirm={async (deleteData) => {
          if (await store.deleteInstance(dialog.instance, deleteData))
            closeDialog();
        }}
      />
    {:else if dialog.type === "login"}
      <LoginDialog instance={dialog.instance} onclose={closeDialog} />
    {:else if dialog.type === "import"}
      <ImportDialog path={dialog.path} onclose={closeDialog} />
    {/if}
  {/if}
{/if}

<Toasts />

<style>
  .center {
    height: 100%;
    display: flex;
    align-items: center;
    justify-content: center;
  }
  .failure {
    padding: 20px;
    display: flex;
    flex-direction: column;
    gap: 12px;
    align-items: center;
    max-width: 420px;
  }
  .shell {
    height: 100%;
    display: flex;
    flex-direction: column;
  }
  .topbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    padding: 10px 20px;
    border-bottom: 1px solid var(--border);
    background: var(--surface);
  }
  .brand {
    display: flex;
    align-items: center;
    gap: 8px;
    font-weight: 650;
  }
  .brand img {
    border-radius: 22%;
  }
  .tabs {
    display: inline-flex;
    padding: 2px;
    border-radius: 9px;
    background: var(--surface-hover);
    gap: 2px;
  }
  .tab {
    padding: 3px 14px;
    border: 0;
    border-radius: 7px;
    background: transparent;
    color: var(--text-2);
    cursor: pointer;
  }
  .tab[aria-current="page"] {
    background: var(--surface);
    color: var(--text);
    font-weight: 600;
    box-shadow: var(--shadow-1);
  }
  .view {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding-top: 12px;
  }
  .loaderr {
    margin: 0 20px 12px;
  }
</style>
