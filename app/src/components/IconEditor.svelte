<script lang="ts">
  import * as api from "../lib/api";
  import { type IconDraft, sameColor, toSpec } from "../lib/icon";
  import { useStore } from "../lib/store.svelte";
  import { strings } from "../lib/strings";
  import { badgeError, cleanBadge, fileName } from "../lib/validate";
  import Icon from "./Icon.svelte";
  import InstanceIcon from "./InstanceIcon.svelte";

  let {
    draft = $bindable(),
    disabled = false,
    error = null,
  }: {
    draft: IconDraft;
    disabled?: boolean;
    /** A backend error about the icon (bad image, bad badge). */
    error?: string | null;
  } = $props();

  const store = useStore();
  const t = strings.form;
  const uid = $props.id();

  let preview = $state<string | null>(null);
  let previewFailed = $state(false);
  // True from the moment the icon changes until its new preview arrives (or fails).
  let previewLoading = $state(false);
  let sequence = 0;

  const badgeProblem = $derived(badgeError(draft.badge));
  // An invalid badge is left out of the preview instead of making it fail.
  const spec = $derived(
    toSpec({ ...draft, badge: badgeProblem ? "" : draft.badge }),
  );

  // Live preview: rendered by the backend, debounced while the user types or drags a color.
  $effect(() => {
    const wanted = spec;
    if (!wanted) {
      preview = null;
      previewFailed = false;
      previewLoading = false;
      return;
    }
    const mine = ++sequence;
    previewLoading = true;
    const timer = setTimeout(async () => {
      try {
        const url = await api.previewDataUrl(wanted);
        if (mine === sequence) {
          preview = url;
          previewFailed = false;
        }
      } catch {
        if (mine === sequence) previewFailed = true;
      } finally {
        if (mine === sequence) previewLoading = false;
      }
    }, 180);
    return () => clearTimeout(timer);
  });

  const selectedPreset = $derived(
    draft.kind === "preset"
      ? store.presets.find(
          (p) => sameColor(p.bg, draft.bg) && sameColor(p.star, draft.star),
        )
      : undefined,
  );

  function choose(bg: string, star: string) {
    draft.kind = "preset";
    draft.bg = bg;
    draft.star = star;
  }

  async function pickImage() {
    const path = await api.pickIconImage().catch(() => null);
    if (path) {
      draft.kind = "custom";
      draft.imagePath = path;
    }
  }
</script>

<fieldset class="editor" {disabled}>
  <legend class="label">{t.iconTitle}</legend>
  <div class="layout">
    <div class="controls">
      <div class="group" role="group" aria-label={t.presets}>
        <div class="swatches">
          {#each store.presets as preset (preset.id)}
            <button
              type="button"
              class="swatch"
              style:background={preset.bg}
              aria-label={t.presetLabel(preset.label)}
              aria-pressed={selectedPreset?.id === preset.id}
              title={preset.label}
              onclick={() => choose(preset.bg, preset.star)}
            >
              <span class="star" style:background={preset.star}></span>
            </button>
          {/each}
        </div>
      </div>

      {#if draft.kind === "preset"}
        <div class="colors">
          <div class="color">
            <label for="{uid}-bg">{t.bg}</label>
            <input
              id="{uid}-bg"
              type="color"
              bind:value={draft.bg}
              aria-label="{t.customColors}: {t.bg}"
            />
          </div>
          <div class="color">
            <label for="{uid}-star">{t.star}</label>
            <input
              id="{uid}-star"
              type="color"
              bind:value={draft.star}
              aria-label="{t.customColors}: {t.star}"
            />
          </div>
        </div>
      {:else}
        <p class="small muted image-name">
          <Icon name="image" size={14} />{t.imageChosen(
            fileName(draft.imagePath),
          )}
        </p>
      {/if}

      <div class="image-actions">
        <button type="button" class="btn" onclick={pickImage}>
          <Icon name="image" size={14} />{t.useImage}
        </button>
        {#if draft.kind === "custom"}
          <button
            type="button"
            class="btn btn-quiet"
            onclick={() => (draft.kind = "preset")}
          >
            {t.removeImage}
          </button>
        {/if}
      </div>

      <div class="field badge">
        <label for="{uid}-badge">{t.badge}</label>
        <input
          id="{uid}-badge"
          class="input"
          value={draft.badge}
          maxlength="2"
          autocomplete="off"
          spellcheck="false"
          aria-invalid={badgeProblem ? "true" : undefined}
          aria-describedby="{uid}-badge-hint"
          oninput={(e) => (draft.badge = cleanBadge(e.currentTarget.value))}
        />
        <span
          id="{uid}-badge-hint"
          class="hint"
          class:error-text={badgeProblem}
        >
          {badgeProblem ?? t.badgeHint}
        </span>
      </div>
    </div>

    <figure class="preview">
      <div class="stage" class:loading={previewLoading} aria-live="polite">
        {#if spec && preview && !previewFailed}
          <InstanceIcon src={preview} name={t.previewAlt} size={112} />
        {:else}
          <div class="blank" role="img" aria-label={t.previewAlt}>
            {#if previewFailed && !previewLoading}<span class="small">
                {t.previewFailed}
              </span>{/if}
          </div>
        {/if}
        {#if previewLoading}
          <div class="spinner" role="status" aria-label={t.previewLoading}>
            <span aria-hidden="true"></span>
          </div>
        {/if}
      </div>
      <figcaption class="small muted">{t.preview}</figcaption>
    </figure>
  </div>
  {#if error}<p class="error-text" role="alert">{error}</p>{/if}
</fieldset>

<style>
  .editor {
    border: 0;
    margin: 0;
    padding: 0;
    min-width: 0;
  }
  legend {
    padding: 0;
    margin-bottom: 8px;
  }
  .layout {
    display: grid;
    grid-template-columns: 1fr 140px;
    gap: 16px;
    align-items: start;
  }
  .controls {
    display: flex;
    flex-direction: column;
    gap: 12px;
    min-width: 0;
  }
  .swatches {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .swatch {
    position: relative;
    width: 32px;
    height: 32px;
    padding: 0;
    border-radius: 9px;
    border: 1px solid var(--border-strong);
    cursor: pointer;
    display: grid;
    place-items: center;
  }
  .swatch[aria-pressed="true"] {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  .star {
    width: 12px;
    height: 12px;
    border-radius: 3px;
    transform: rotate(45deg);
  }
  .colors {
    display: flex;
    gap: 16px;
  }
  .color {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .image-actions {
    display: flex;
    gap: 6px;
    flex-wrap: wrap;
  }
  .image-name {
    display: flex;
    align-items: center;
    gap: 6px;
    word-break: break-all;
  }
  .badge {
    max-width: 200px;
  }
  .badge .input {
    width: 72px;
    text-transform: uppercase;
    text-align: center;
    font-weight: 600;
  }
  .preview {
    margin: 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
  }
  .stage {
    position: relative;
    width: 140px;
    height: 140px;
    display: grid;
    place-items: center;
    border-radius: 14px;
    background:
      linear-gradient(45deg, var(--surface-hover) 25%, transparent 25%) 0 0 /
        16px 16px,
      linear-gradient(-45deg, var(--surface-hover) 25%, transparent 25%) 0 8px /
        16px 16px,
      var(--surface-2);
    border: 1px solid var(--border);
  }
  /* The previous icon stays visible, dimmed, under a spinner while the new one renders. */
  .stage.loading > :global(:not(.spinner)) {
    opacity: 0.45;
    transition: opacity 120ms ease;
  }
  .spinner {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    pointer-events: none;
  }
  .spinner span {
    width: 28px;
    height: 28px;
    border-radius: 50%;
    border: 3px solid var(--border);
    border-top-color: var(--accent);
    animation: spin 0.8s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .spinner span {
      animation: pulse 1.6s ease-in-out infinite;
    }
    @keyframes pulse {
      50% {
        opacity: 0.4;
      }
    }
  }
  .blank {
    width: 112px;
    height: 112px;
    border-radius: 22%;
    background: var(--surface-hover);
    display: grid;
    place-items: center;
    text-align: center;
    padding: 8px;
  }
  @media (max-width: 520px) {
    .layout {
      grid-template-columns: 1fr;
    }
  }
</style>
