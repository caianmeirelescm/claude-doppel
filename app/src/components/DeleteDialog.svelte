<script lang="ts">
  import type { InstanceView } from "../lib/api";
  import { strings } from "../lib/strings";
  import Modal from "./Modal.svelte";

  let {
    instance,
    onconfirm,
    oncancel,
  }: {
    instance: InstanceView;
    /** `deleteData` is `false` unless the user ticked the box: the login and data are kept by default. */
    onconfirm: (deleteData: boolean) => void | Promise<void>;
    oncancel: () => void;
  } = $props();

  const t = strings.delete;
  const uid = $props.id();

  let deleteData = $state(false);
  let working = $state(false);

  async function confirm(event: SubmitEvent) {
    event.preventDefault();
    if (working || instance.running) return;
    working = true;
    try {
      await onconfirm(deleteData);
    } finally {
      working = false;
    }
  }
</script>

<Modal
  title={t.title(instance.name)}
  onclose={oncancel}
  dismissible={!working}
  width={440}
>
  <form class="modal-form" onsubmit={confirm}>
    <div class="modal-body">
      <p>{t.body(instance.name)}</p>

      {#if instance.running}
        <p class="alert alert-warn" role="alert">{t.running}</p>
      {/if}

      <div class="option">
        <input id="{uid}-data" type="checkbox" bind:checked={deleteData} />
        <div>
          <label for="{uid}-data" class="label">{t.dataLabel}</label>
          <p class="hint" aria-live="polite">
            {deleteData
              ? t.dataDelete(instance.data_dir)
              : t.dataKeep(instance.data_dir)}
          </p>
        </div>
      </div>
    </div>
    <div class="modal-footer">
      <button
        type="button"
        class="btn"
        onclick={oncancel}
        disabled={working}
        data-autofocus
      >
        {strings.common.cancel}
      </button>
      <button
        type="submit"
        class="btn btn-danger"
        disabled={working || instance.running}
      >
        {t.confirm}
      </button>
    </div>
  </form>
</Modal>

<style>
  .option {
    display: flex;
    gap: 10px;
    align-items: flex-start;
    padding: 10px 12px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--surface-2);
  }
  .option input {
    margin-top: 2px;
    flex: none;
  }
  .option .hint {
    overflow-wrap: anywhere;
  }
</style>
