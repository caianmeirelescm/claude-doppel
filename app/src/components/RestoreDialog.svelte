<script lang="ts">
  import type { KeptProfile } from "../lib/api";
  import { errorText, useStore } from "../lib/store.svelte";
  import { strings } from "../lib/strings";
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";
  import ProgressBar from "./ProgressBar.svelte";

  let { onclose }: { onclose: () => void } = $props();

  const store = useStore();
  const t = strings.restore;
  const uid = $props.id();

  const build = $derived(store.build?.kind === "restore" ? store.build : null);
  const busy = $derived(build?.running === true);
  const failure = $derived(build && !build.running ? build.error : null);

  // After a refusal about the name, the row being restored gets a field to choose another one.
  let renameId = $state<string | null>(null);
  let newName = $state("");
  $effect(() => {
    if (
      failure?.code === "invalid" &&
      build &&
      /name|already exists/i.test(failure.message)
    ) {
      const profile = store.kept.find((k) => k.id === build.key);
      if (profile && renameId !== profile.id) {
        renameId = profile.id;
        newName = profile.name;
      }
    }
  });

  const restoreBlocked = $derived(
    !store.canCreate && !busy
      ? store.limitReached
        ? t.limit(store.count, store.max)
        : strings.card.busyTooltip
      : undefined,
  );

  function date(profile: KeptProfile): string {
    const when = new Date(profile.deleted_at);
    return Number.isNaN(when.getTime())
      ? profile.deleted_at
      : when.toLocaleDateString();
  }

  async function restore(profile: KeptProfile) {
    if (busy) return;
    store.clearBuild();
    const name = renameId === profile.id ? newName.trim() : undefined;
    const result = await store.restoreKept(profile, name);
    if (result) onclose();
  }

  async function forget(profile: KeptProfile) {
    if (busy) return;
    await store.forgetKept(profile);
  }

  function close() {
    if (busy) return;
    store.clearBuild();
    onclose();
  }
</script>

<Modal title={t.title} onclose={close} dismissible={!busy} width={560}>
  <div class="modal-form">
    <div class="modal-body">
      <p class="muted small">{t.lead}</p>

      {#if store.kept.length === 0}
        <p class="muted" role="status">{t.empty}</p>
      {:else}
        <ul class="kept" aria-label={t.title}>
          {#each store.kept as profile (profile.id)}
            {@const working = busy && build?.key === profile.id}
            <li class="row" aria-label={profile.name}>
              <div class="info">
                <strong>{profile.name}</strong>
                <span class="small muted">{t.deletedOn(date(profile))}</span>
                <span class="small muted mono">
                  {t.folder(profile.data_dir)}
                </span>
                {#if !profile.data_exists}
                  <span class="small error-text">{t.folderMissing}</span>
                {/if}
              </div>
              <div class="actions">
                {#if profile.data_exists}
                  <button
                    type="button"
                    class="btn btn-primary"
                    aria-label={t.restoreAria(profile.name)}
                    disabled={busy || !store.canCreate}
                    title={restoreBlocked}
                    onclick={() => restore(profile)}
                  >
                    {#if working}<span class="spinner" aria-hidden="true"
                      ></span>{/if}{t.restore}
                  </button>
                {/if}
                <button
                  type="button"
                  class="btn"
                  aria-label={t.forgetAria(profile.name)}
                  disabled={busy}
                  onclick={() => forget(profile)}
                >
                  {t.forget}
                </button>
              </div>
              {#if renameId === profile.id}
                <div class="field rename">
                  <label for="{uid}-name">{t.nameLabel}</label>
                  <input
                    id="{uid}-name"
                    class="input"
                    bind:value={newName}
                    autocomplete="off"
                    spellcheck="false"
                    disabled={busy}
                  />
                  <span class="hint">{t.nameHint}</span>
                </div>
              {/if}
            </li>
          {/each}
        </ul>
        <p class="hint">{t.forgetHint}</p>
      {/if}

      {#if busy}
        <ProgressBar progress={build?.progress ?? null} label={t.title} />
      {:else if failure}
        <div class="alert alert-error" role="alert">
          <Icon name="alert" />
          <span>{errorText(failure)}</span>
        </div>
      {/if}
    </div>
    <div class="modal-footer">
      <button
        type="button"
        class="btn"
        onclick={close}
        disabled={busy}
        data-autofocus
      >
        {t.close}
      </button>
    </div>
  </div>
</Modal>

<style>
  .kept {
    list-style: none;
    margin: 12px 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
    align-items: center;
    justify-content: space-between;
    padding: 10px 12px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--surface-2);
  }
  .info {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
    flex: 1;
  }
  .info .mono {
    overflow-wrap: anywhere;
  }
  .actions {
    display: flex;
    gap: 8px;
    flex: none;
  }
  .rename {
    flex-basis: 100%;
  }
</style>
