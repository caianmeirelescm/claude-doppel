<script lang="ts">
  import { useStore } from "../lib/store.svelte";
  import { errorText } from "../lib/store.svelte";
  import { strings } from "../lib/strings";
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";
  import ProgressBar from "./ProgressBar.svelte";

  let { path, onclose }: { path: string; onclose: () => void } = $props();

  const store = useStore();
  const t = strings.importCopy;

  const build = $derived(store.build?.kind === "adopt" ? store.build : null);
  const busy = $derived(build?.running === true);

  async function retry() {
    const result = await build?.retry?.();
    if (result) onclose();
  }

  function close() {
    if (busy) return;
    store.clearBuild();
    onclose();
  }
</script>

<Modal title={t.title} onclose={close} dismissible={!busy} width={480}>
  <div class="modal-form">
    <div class="modal-body">
      <p class="muted small">{t.hint}</p>
      <p class="mono">{path}</p>
      {#if busy}
        <ProgressBar progress={build?.progress ?? null} label={t.title} />
      {:else if build?.error}
        <div class="alert alert-error" role="alert">
          <Icon name="alert" />
          <span>{errorText(build.error)}</span>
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
      {#if build?.error}
        <button type="button" class="btn btn-primary" onclick={retry}>
          {strings.common.retry}
        </button>
      {/if}
    </div>
  </div>
</Modal>
