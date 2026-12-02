<script lang="ts">
  import type { InstanceView } from "../lib/api";
  import { strings } from "../lib/strings";

  let { instance }: { instance: InstanceView } = $props();

  const kind = $derived(
    instance.status === "up_to_date"
      ? "ok"
      : instance.status === "outdated"
        ? "warn"
        : "danger",
  );
</script>

<span class="chips">
  <span class="chip {kind}" data-status={instance.status}>
    <span class="dot" aria-hidden="true"></span>{strings.status[
      instance.status
    ]}
  </span>
  {#if instance.running}
    <span class="chip running" data-status="running">
      <span class="dot pulse" aria-hidden="true"></span>{strings.status.running}
    </span>
  {/if}
</span>

<style>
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
    border-radius: 999px;
    font-size: 11.5px;
    font-weight: 600;
    white-space: nowrap;
  }
  .dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: currentColor;
  }
  .ok {
    background: var(--ok-soft);
    color: var(--ok-text);
  }
  .warn {
    background: var(--warn-soft);
    color: var(--warn-text);
  }
  .danger {
    background: var(--danger-soft);
    color: var(--danger-text);
  }
  .running {
    background: var(--info-soft);
    color: var(--info-text);
  }
  .pulse {
    animation: pulse 1.6s ease-in-out infinite;
  }
  @keyframes pulse {
    50% {
      opacity: 0.35;
    }
  }
</style>
