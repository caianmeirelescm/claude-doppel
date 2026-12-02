<script lang="ts">
  import type { IconSpec } from "../lib/api";
  import { useStore } from "../lib/store.svelte";

  let {
    spec,
    name,
    size = 56,
    src,
  }: {
    spec?: IconSpec;
    name: string;
    size?: number;
    /** A ready picture (the live preview); when set, `spec` is not rendered through the cache. */
    src?: string | null;
  } = $props();

  const store = useStore();

  $effect(() => {
    if (spec && src === undefined) void store.ensureIcon(spec);
  });

  const url = $derived(
    src !== undefined ? src : spec ? store.iconUrl(spec) : undefined,
  );
  const color = $derived(spec?.type === "preset" ? spec.bg : "#8a8a93");
</script>

{#if url}
  <img
    class="icon"
    src={url}
    alt=""
    width={size}
    height={size}
    style:width="{size}px"
    style:height="{size}px"
  />
{:else}
  <span
    class="icon placeholder"
    role="img"
    aria-label={name}
    style:width="{size}px"
    style:height="{size}px"
    style:background={color}
    style:font-size="{Math.round(size * 0.42)}px"
  >
    {name.trim().charAt(0).toUpperCase()}
  </span>
{/if}

<style>
  .icon {
    flex: none;
    display: block;
    border-radius: 22%;
    object-fit: contain;
  }
  .placeholder {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: #fff;
    font-weight: 700;
    opacity: 0.85;
  }
</style>
