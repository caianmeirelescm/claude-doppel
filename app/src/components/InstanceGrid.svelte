<script lang="ts">
  import { useStore } from "../lib/store.svelte";
  import { strings } from "../lib/strings";
  import Icon from "./Icon.svelte";
  import InstanceCard from "./InstanceCard.svelte";
  import ProgressBar from "./ProgressBar.svelte";

  const store = useStore();
  const t = strings.grid;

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
    <div class="empty">
      <img src="/doppel.png" alt="" width="88" height="88" />
      <h2>{t.emptyTitle}</h2>
      <p class="muted">{t.emptyBody}</p>
      <div class="empty-actions">
        <button
          type="button"
          class="btn btn-primary btn-lg"
          disabled={!store.canCreate}
          onclick={() => (store.dialog = { type: "form", mode: "create" })}
        >
          <Icon name="plus" />{t.emptyCta}
        </button>
        <button
          type="button"
          class="btn btn-quiet"
          disabled={!store.canBuild}
          onclick={() => store.startImport()}
        >
          {strings.header.importCopy}
        </button>
      </div>
    </div>
  {:else}
    <ul class="grid">
      {#each store.instances as instance (instance.id)}
        <li><InstanceCard {instance} /></li>
      {/each}
    </ul>
  {/if}
</section>

<style>
  .grid-wrap {
    display: flex;
    flex-direction: column;
    gap: 14px;
    padding: 4px 20px 24px;
  }
  .grid {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(300px, 1fr));
    gap: 14px;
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
  .empty img {
    border-radius: 22%;
  }
  .empty-actions {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    margin-top: 8px;
  }
</style>
