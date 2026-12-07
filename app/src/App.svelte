<script lang="ts">
  import { onMount } from "svelte";

  import AboutPage from "./components/AboutPage.svelte";
  import Banner from "./components/Banner.svelte";
  import DeleteDialog from "./components/DeleteDialog.svelte";
  import ImportDialog from "./components/ImportDialog.svelte";
  import Icon from "./components/Icon.svelte";
  import InstanceForm from "./components/InstanceForm.svelte";
  import InstanceGrid from "./components/InstanceGrid.svelte";
  import LoginDialog from "./components/LoginDialog.svelte";
  import RestoreDialog from "./components/RestoreDialog.svelte";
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

  const tabs: { id: View; label: string; icon: "grid" | "gear" | "info" }[] = [
    { id: "instances", label: strings.nav.instances, icon: "grid" },
    { id: "settings", label: strings.nav.settings, icon: "gear" },
    { id: "about", label: strings.nav.about, icon: "info" },
  ];

  function closeDialog() {
    store.dialog = null;
  }
</script>

{#if store.loading && !store.status}
  <div class="screen center muted" role="status">
    <div class="drag-strip" data-tauri-drag-region></div>
    <span class="spinner" aria-hidden="true"></span>&nbsp;{strings.common
      .loading}
  </div>
{:else if !store.status}
  <div class="screen center">
    <div class="drag-strip" data-tauri-drag-region></div>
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
  <div class="window">
    <aside class="sidebar">
      <div class="sidebar-top" data-tauri-drag-region></div>
      <div class="brand">
        <img src="/doppel.png" alt="" width="24" height="24" />
        <span>{PRODUCT}</span>
      </div>
      <nav aria-label={strings.nav.main} class="side-nav">
        {#each tabs as tab (tab.id)}
          <button
            type="button"
            class="side-item"
            aria-current={store.view === tab.id ? "page" : undefined}
            onclick={() => (store.view = tab.id)}
          >
            <span class="glyph"><Icon name={tab.icon} size={17} /></span>
            <span class="label">{tab.label}</span>
            {#if tab.id === "instances"}
              <span class="side-count" aria-hidden="true">
                {store.count}
              </span>
            {:else if tab.id === "settings" && store.updateAvailable}
              <span class="side-badge" title={strings.update.badge}>
                <span class="sr-only">{strings.update.badge}</span>
              </span>
            {/if}
          </button>
        {/each}
      </nav>
    </aside>

    <div class="content">
      <div class="scroll">
        {#if store.view === "instances"}
          <Toolbar />
        {:else}
          <header class="toolbar">
            <div class="title-block" data-tauri-drag-region>
              <h1 data-tauri-drag-region>
                {store.view === "settings"
                  ? strings.nav.settings
                  : strings.nav.about}
              </h1>
            </div>
          </header>
        {/if}

        {#if store.claudeMissing}
          <Banner />
        {/if}

        <main class="view">
          {#if store.view === "instances"}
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
    </div>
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
    {:else if dialog.type === "restore"}
      <RestoreDialog onclose={closeDialog} />
    {/if}
  {/if}
{/if}

<Toasts />

<style>
  .center {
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
  .loaderr {
    margin: 0 20px 12px;
  }
</style>
