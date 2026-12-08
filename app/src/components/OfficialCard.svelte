<script lang="ts">
  // The installed official Claude app, read-only: Doppel shows it, opens it and asks it to quit, and offers nothing
  // that would change it (no edit, rebuild, repair, delete, sign-in or icon). It is not an instance and takes no slot.
  import type { OfficialApp } from "../lib/api";
  import { useStore } from "../lib/store.svelte";
  import { strings } from "../lib/strings";
  import Icon from "./Icon.svelte";
  import InstanceIcon from "./InstanceIcon.svelte";

  let { official }: { official: OfficialApp } = $props();

  const store = useStore();
  const t = strings.official;

  $effect(() => {
    // Read again when the install changes (path or version).
    void official.path;
    void official.version;
    void store.ensureOfficialIcon();
  });
</script>

<article
  class="card card-surface official"
  aria-label={t.label(official.name)}
  data-official="true"
>
  <div class="top">
    <InstanceIcon name={official.name} size={56} src={store.officialIcon} />
    <div class="info">
      <h3 class="name">{official.name}</h3>
      <p class="muted version">{t.version(official.version)}</p>
      <span class="chips">
        <span class="chip tag" data-status="official">{t.tag}</span>
        {#if official.running}
          <span class="chip running" data-status="running">
            <span class="dot pulse" aria-hidden="true"></span>{strings.status
              .running}
          </span>
        {/if}
      </span>
    </div>
  </div>

  <div class="notes small muted">
    <p>{t.note}</p>
  </div>

  <div class="actions" role="group" aria-label={t.actions(official.name)}>
    {#if official.running}
      <button
        type="button"
        class="btn"
        title={t.quitTooltip}
        onclick={() => store.quitOfficial()}
      >
        <Icon name="stop" size={14} />{t.quit}
      </button>
    {:else}
      <button
        type="button"
        class="btn"
        title={t.openTooltip}
        onclick={() => store.openOfficial()}
      >
        <Icon name="play" size={14} />{t.open}
      </button>
    {/if}
  </div>
</article>

<style>
  .card {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 16px;
    min-width: 0;
  }
  .top {
    display: flex;
    gap: 14px;
    align-items: center;
  }
  .info {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
  }
  .name {
    font-size: 15px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .version {
    font-size: 12px;
  }
  .notes {
    min-height: 18px;
  }
  .chips {
    display: inline-flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .chip {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 1px 8px 1px 7px;
    border-radius: var(--radius-pill);
    font-size: 11.5px;
    font-weight: 600;
    white-space: nowrap;
  }
  /* Outlined, so it never reads as a status: the status chips are filled. */
  .tag {
    padding: 0 8px;
    border: 1px solid var(--text-3);
    color: var(--text-2);
  }
  .running {
    background: var(--info-soft);
    color: var(--info-text);
  }
  .dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: currentColor;
  }
  .pulse {
    animation: pulse 1.6s ease-in-out infinite;
  }
  @keyframes pulse {
    50% {
      opacity: 0.35;
    }
  }
  .actions {
    display: flex;
    align-items: center;
    gap: 2px;
    margin: auto -6px -6px;
    padding-top: 10px;
    border-top: 1px solid var(--separator);
  }
  @media (forced-colors: active) {
    /* The filled chip loses its background: a system border keeps it a chip. */
    .running {
      border: 1px solid CanvasText;
    }
  }
</style>
