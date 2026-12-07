<script lang="ts">
  import { useStore } from "../lib/store.svelte";
  import { strings } from "../lib/strings";
  import Icon from "./Icon.svelte";
  import InstanceCard from "./InstanceCard.svelte";
  import OfficialCard from "./OfficialCard.svelte";
  import ProgressBar from "./ProgressBar.svelte";
  import SigningSetup from "./SigningSetup.svelte";

  const store = useStore();
  const t = strings.grid;

  /** First run: there is nothing to build with yet, so the signing step comes before "New instance". */
  const needsSigning = $derived(store.needsSigning);

  const bulk = $derived(
    store.build?.running === true && store.build.kind === "rebuild_all",
  );
  const bulkLine = $derived.by(() => {
    const total = store.outdated.length;
    const at = store.outdated.findIndex((i) => i.id === store.build?.activeKey);
    return at >= 0
      ? t.updating(at + 1, total, store.outdated[at].name)
      : t.updatingAll;
  });
</script>

<section class="grid-wrap" aria-label={t.title}>
  {#if store.summary}
    {@const failed = store.summary.items.filter((i) => !i.ok)}
    <div class="alert alert-error" role="alert">
      <Icon name="alert" />
      <div class="grow">
        <p>
          {t.summaryFailed(
            store.summary.items.length - failed.length,
            failed.length,
          )}
        </p>
        <ul>
          {#each failed as item (item.id)}
            <li><strong>{item.name}:</strong> {item.error?.message}</li>
          {/each}
        </ul>
      </div>
      <button
        type="button"
        class="btn btn-quiet"
        onclick={() => (store.summary = null)}
      >
        {strings.common.dismiss}
      </button>
    </div>
  {/if}

  {#if bulk}
    <div class="panel bulk">
      <p>{bulkLine}</p>
      <ProgressBar
        progress={store.build?.progress ?? null}
        label={t.updatingAll}
      />
    </div>
  {/if}

  {#if store.instances.length === 0}
    {#if store.official}
      <ul class="grid">
        <li><OfficialCard official={store.official} /></li>
      </ul>
    {/if}
    <div class="empty" class:after-official={store.official !== null}>
      <img src="/doppel.png" alt="" width="88" height="88" />
      <h2>{t.emptyTitle}</h2>
      <p class="muted">{t.emptyBody}</p>
      {#if needsSigning}
        <section class="panel signing-step" aria-labelledby="first-run-signing">
          <h3 id="first-run-signing">{strings.signingSetup.firstRunTitle}</h3>
          <p class="muted">{strings.signingSetup.firstRunLead}</p>
          <SigningSetup />
          <button
            type="button"
            class="btn btn-quiet"
            onclick={() => (store.view = "settings")}
          >
            {strings.signingSetup.elsewhere}
          </button>
        </section>
        <p class="step2 muted">{strings.signingSetup.firstRunStep2}</p>
      {/if}
      <div class="empty-actions">
        <button
          type="button"
          class="btn btn-primary btn-lg"
          disabled={!store.canCreate || needsSigning}
          onclick={() => (store.dialog = { type: "form", mode: "create" })}
        >
          <Icon name="plus" />{t.emptyCta}
        </button>
        {#if !store.shortcut}
          <button
            type="button"
            class="btn btn-quiet"
            disabled={!store.canBuild}
            onclick={() => store.startImport()}
          >
            {strings.header.importCopy}
          </button>
        {/if}
      </div>
    </div>
  {:else}
    <ul class="grid">
      {#if store.official}
        <li><OfficialCard official={store.official} /></li>
      {/if}
      {#each store.instances as instance (instance.id)}
        <li><InstanceCard {instance} /></li>
      {/each}
      {#if store.canCreate}
        <!-- A pointer shortcut for the toolbar's "New instance": hidden from assistive tech so the action is not announced twice. -->
        <li class="new-row" aria-hidden="true">
          <button
            type="button"
            class="tile-new"
            tabindex="-1"
            onclick={() => (store.dialog = { type: "form", mode: "create" })}
          >
            <span class="tile-plus"><Icon name="plus" size={16} /></span>
            <span class="tile-title">{strings.header.newInstance}</span>
            {#if t.tileHint}<span class="tile-hint">{t.tileHint}</span>{/if}
          </button>
        </li>
      {/if}
    </ul>
  {/if}
</section>

<style>
  .grid-wrap {
    display: flex;
    flex-direction: column;
    gap: 14px;
    padding: 4px 20px 0;
  }
  .grid {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(280px, 1fr));
    gap: 14px;
  }
  .grid > li {
    min-width: 0;
    display: flex;
  }
  .grid > li > :global(.card) {
    flex: 1;
  }
  .new-row {
    grid-column: 1 / -1;
  }
  .tile-new {
    width: 100%;
    min-height: 64px;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 10px;
    padding: 12px;
    background: transparent;
    font-weight: 500;
    cursor: pointer;
  }
  .tile-plus {
    display: inline-grid;
    place-items: center;
    width: 30px;
    height: 30px;
    border-radius: 50%;
    background: color-mix(in srgb, var(--text) 8%, transparent);
  }
  .tile-hint {
    font-weight: 400;
    font-size: 12px;
    color: var(--text-3);
  }
  .grow {
    flex: 1;
  }
  .grow ul {
    margin: 4px 0 0;
    padding-left: 18px;
  }
  .bulk {
    padding: 12px 16px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .empty {
    display: flex;
    flex-direction: column;
    align-items: center;
    text-align: center;
    gap: 10px;
    max-width: 440px;
    margin: 56px auto 0;
  }
  .empty.after-official {
    margin-top: 28px;
  }
  .empty img {
    border-radius: 22%;
  }
  .signing-step {
    width: 100%;
    padding: 16px 18px;
    display: flex;
    flex-direction: column;
    align-items: stretch;
    gap: 10px;
    text-align: left;
  }
  .signing-step :global(.btn-quiet) {
    align-self: flex-start;
  }
  .step2 {
    margin: 2px 0 0;
    font-size: 12.5px;
  }
  .empty-actions {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    margin-top: 8px;
  }
</style>
