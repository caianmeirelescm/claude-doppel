<script lang="ts">
  import * as api from "../lib/api";
  import { errorText, useStore } from "../lib/store.svelte";
  import { strings } from "../lib/strings";
  import Icon from "./Icon.svelte";

  const store = useStore();
  const t = strings.banner;
  let error = $state<string | null>(null);

  async function locate() {
    error = null;
    try {
      const path = await api.pickClaudeAppPath();
      if (!path) return;
      await api.pickBaseApp(path);
      await store.refreshStatus();
    } catch (e) {
      error = errorText(api.toApiError(e));
    }
  }
</script>

<div class="alert alert-warn banner" role="alert">
  <Icon name="alert" />
  <div class="body">
    <p>{t.claudeMissing}</p>
    {#if error}<p class="small">{error}</p>{/if}
  </div>
  <div class="buttons">
    <button
      type="button"
      class="btn"
      onclick={() => api.openDownloadPage().catch(() => {})}
    >
      {t.download}
    </button>
    {#if !store.shortcut}
      <button type="button" class="btn btn-quiet" onclick={locate}>
        {t.locate}
      </button>
    {/if}
    <button
      type="button"
      class="btn btn-quiet"
      onclick={() => store.checkAgain()}
    >
      {t.checkAgain}
    </button>
  </div>
</div>

<style>
  .banner {
    margin: 0 20px 12px;
    align-items: center;
    flex-wrap: wrap;
  }
  .body {
    flex: 1 1 260px;
    min-width: 0;
  }
  .buttons {
    display: flex;
    gap: 6px;
    flex-wrap: wrap;
  }
</style>
