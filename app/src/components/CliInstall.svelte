<script lang="ts">
  import { onMount } from "svelte";

  import * as api from "../lib/api";
  import type { CliInstallStatus } from "../lib/api";
  import { errorText, useStore } from "../lib/store.svelte";
  import { strings } from "../lib/strings";
  import Icon from "./Icon.svelte";

  const store = useStore();
  const t = strings.cli;

  let status = $state<CliInstallStatus | null>(null);
  let busy = $state(false);
  let error = $state<string | null>(null);

  onMount(() => {
    api
      .cliInstallStatus()
      .then((s) => (status = s))
      .catch((e) => (error = errorText(api.toApiError(e))));
  });

  async function run(
    action: () => Promise<CliInstallStatus>,
    message: string,
  ): Promise<void> {
    busy = true;
    error = null;
    try {
      status = await action();
      store.toast("info", message);
    } catch (e) {
      error = errorText(api.toApiError(e));
    } finally {
      busy = false;
    }
  }

  const link = $derived(status?.link);
  const needsReplace = $derived(link?.state === "points_elsewhere");
  const canInstall = $derived(
    !!status?.available && link?.state !== "blocked" && !busy,
  );
</script>

<div class="cli">
  <p class="muted">{t.lead}</p>

  {#if status}
    <p class="state" data-state={link?.state} role="status">
      {#if link?.state === "installed"}
        {t.installed(status.link_path)}
      {:else if link?.state === "points_elsewhere"}
        {t.elsewhere(link.target)}
      {:else if link?.state === "blocked"}
        {t.blocked}
      {:else}
        {t.notInstalled(status.link_path)}
      {/if}
    </p>

    {#if !status.available}
      <p class="hint">{status.unavailable_reason ?? t.unavailable}</p>
    {/if}

    <div class="buttons">
      {#if link?.state !== "installed"}
        <button
          type="button"
          class="btn"
          disabled={!canInstall}
          onclick={() =>
            run(
              () => api.installCli(needsReplace),
              needsReplace ? t.replaced : t.done,
            )}
        >
          {#if busy}<span class="spinner" aria-hidden="true"></span>{t.working}
          {:else}{needsReplace ? t.replace : t.install}{/if}
        </button>
      {/if}
      {#if link?.state === "installed"}
        <button
          type="button"
          class="btn btn-quiet"
          disabled={busy}
          onclick={() => run(api.uninstallCli, t.removed)}
        >
          {t.remove}
        </button>
      {/if}
    </div>

    {#if link?.state === "installed" && !status.on_path}
      <p class="alert alert-warn" role="note">
        <Icon name="alert" />
        <span>
          <strong>{t.pathTitle(status.bin_dir)}.</strong>
          {t.pathHint}
          <code class="mono">{t.pathLine}</code>
        </span>
      </p>
    {/if}
  {/if}

  {#if error}<p class="error-text" role="alert">{error}</p>{/if}
</div>

<style>
  .cli {
    display: flex;
    flex-direction: column;
    gap: 10px;
    align-items: flex-start;
  }
  .state {
    margin: 0;
  }
  .buttons {
    display: flex;
    gap: 8px;
    flex-wrap: wrap;
  }
  .alert {
    align-self: stretch;
    text-align: left;
  }
  code {
    display: block;
    margin-top: 4px;
    user-select: all;
  }
</style>
