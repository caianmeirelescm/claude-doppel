<script lang="ts">
  import { strings } from "../lib/strings";

  let {
    progress,
    label = strings.progress.label,
  }: {
    progress: { index: number; total: number; label: string } | null;
    label?: string;
  } = $props();

  // The last step is `done`: the bar position is index / (total - 1).
  const percent = $derived(
    progress && progress.total > 1
      ? Math.min(100, Math.round((progress.index / (progress.total - 1)) * 100))
      : 0,
  );
</script>

<div class="progress">
  <div
    class="bar"
    role="progressbar"
    aria-label={label}
    aria-valuemin="0"
    aria-valuemax="100"
    aria-valuenow={percent}
    aria-valuetext={progress?.label ?? strings.progress.starting}
  >
    <div class="fill" style:width="{percent}%"></div>
  </div>
  <p class="step small muted" aria-live="polite">
    {progress?.label ?? strings.progress.starting}
  </p>
</div>

<style>
  .progress {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .bar {
    height: 6px;
    border-radius: 3px;
    background: var(--border);
    overflow: hidden;
  }
  .fill {
    height: 100%;
    background: var(--accent);
    border-radius: 3px;
    transition: width 0.25s ease;
  }
</style>
