<script lang="ts">
  import type { InstanceView } from "../lib/api";
  import { useStore } from "../lib/store.svelte";
  import { strings } from "../lib/strings";
  import Icon from "./Icon.svelte";
  import InstanceIcon from "./InstanceIcon.svelte";
  import ProgressBar from "./ProgressBar.svelte";
  import StatusChip from "./StatusChip.svelte";

  let { instance }: { instance: InstanceView } = $props();

  const store = useStore();
  const t = strings.card;

  const outdated = $derived(instance.status === "outdated");
  const building = $derived(
    store.build?.running === true && store.build.activeKey === instance.id,
  );
  const rebuildBlocked = $derived(!store.canBuild || instance.running);
  const rebuildTip = $derived(
    !store.status?.base
      ? t.needsClaude
      : store.needsSigning
        ? strings.header.signingTooltip
        : store.busy
          ? t.busyTooltip
          : instance.running
            ? t.rebuildRunning
            : undefined,
  );
</script>

<article
  class="card card-surface"
  aria-label={instance.name}
  data-instance={instance.slug}
>
  <div class="top">
    <InstanceIcon spec={instance.icon} name={instance.name} size={56} />
    <div class="info">
      <h3 class="name">{instance.name}</h3>
      <p class="muted version">{t.builtFrom(instance.built_from_version)}</p>
      <StatusChip {instance} />
    </div>
  </div>

  <div class="notes small muted">
    {#if outdated && instance.base_version}
      <p>
        {t.versionUpdate(instance.built_from_version, instance.base_version)}
      </p>
    {/if}
    {#if instance.status === "broken"}
      <p class="bad">{instance.status_detail ?? t.brokenHint}</p>
    {:else if instance.status === "missing_app"}
      <p class="bad">{t.missingHint}</p>
    {/if}
    {#if instance.skipped_version}
      <p>{t.skipped(instance.skipped_version)}</p>
    {/if}
    {#if !store.shortcut}
      <p class="update-check" data-on={instance.update_check}>
        <span class="dot" aria-hidden="true"></span>
        {instance.update_check ? t.updateCheckOn : t.updateCheckOff}
      </p>
    {/if}
  </div>

  {#if building}
    <ProgressBar
      progress={store.build?.progress ?? null}
      label={t.actions(instance.name)}
    />
  {:else}
    <div class="actions" role="group" aria-label={t.actions(instance.name)}>
      {#if instance.running}
        <button type="button" class="btn" onclick={() => store.quit(instance)}>
          <Icon name="stop" size={14} />{t.quit}
        </button>
      {:else}
        <button
          type="button"
          class="btn"
          disabled={instance.status === "missing_app"}
          onclick={() => store.open(instance)}
        >
          <Icon name="play" size={14} />{t.open}
        </button>
      {/if}
      <button
        type="button"
        class="btn {outdated ? 'btn-primary' : 'btn-quiet'}"
        disabled={rebuildBlocked}
        title={rebuildTip}
        onclick={() => store.rebuild(instance)}
      >
        <Icon name="refresh" size={14} />{outdated ? t.update : t.rebuild}
      </button>
      <span class="spacer"></span>
      <button
        type="button"
        class="btn btn-quiet btn-icon"
        aria-label={t.signIn}
        title={t.signInTooltip}
        onclick={() => (store.dialog = { type: "login", instance })}
      >
        <Icon name="sign-in" size={15} />
      </button>
      <button
        type="button"
        class="btn btn-quiet btn-icon"
        aria-label={t.edit}
        title={t.edit}
        disabled={store.busy}
        onclick={() =>
          (store.dialog = { type: "form", mode: "edit", instance })}
      >
        <Icon name="pencil" size={15} />
      </button>
      <button
        type="button"
        class="btn btn-quiet btn-icon"
        aria-label="{t.delete} {instance.name}"
        title={t.delete}
        disabled={store.busy}
        onclick={() => (store.dialog = { type: "delete", instance })}
      >
        <Icon name="trash" size={15} />
      </button>
    </div>
  {/if}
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
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-height: 18px;
  }
  .bad {
    color: var(--danger-text);
  }
  .update-check {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .update-check .dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--text-3);
  }
  .update-check[data-on="true"] .dot {
    background: var(--ok);
  }
  .actions {
    display: flex;
    align-items: center;
    gap: 2px;
    margin: auto -6px -6px;
    padding-top: 10px;
    border-top: 1px solid var(--separator);
  }
  .actions :global(.btn:first-child) {
    margin-right: 4px;
  }
  .spacer {
    flex: 1;
  }
</style>
