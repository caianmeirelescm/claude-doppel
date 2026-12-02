<script lang="ts">
  // Small inline SVG icons (24x24 grid, stroke based), so no icon library is needed.
  type Name =
    | "plus"
    | "chevron-down"
    | "trash"
    | "pencil"
    | "play"
    | "refresh"
    | "key"
    | "x"
    | "check"
    | "alert"
    | "info"
    | "download"
    | "folder"
    | "image"
    | "stop"
    | "layers";

  let { name, size = 16 }: { name: Name; size?: number } = $props();

  const PATHS: Record<Name, string[]> = {
    plus: ["M12 5v14", "M5 12h14"],
    "chevron-down": ["M6 9l6 6 6-6"],
    trash: [
      "M4 7h16",
      "M10 11v6",
      "M14 11v6",
      "M6 7l1 12a2 2 0 002 2h6a2 2 0 002-2l1-12",
      "M9 7V4h6v3",
    ],
    pencil: ["M4 20l4-1 11-11a2.1 2.1 0 00-3-3L5 16l-1 4z", "M14 7l3 3"],
    play: ["M7 4.5v15l12-7.5-12-7.5z"],
    refresh: ["M20 11a8 8 0 10-2.3 5.7", "M20 4v7h-7"],
    key: ["M14.5 9.5a4 4 0 11-3 3L4 20v-3h3v-3h3l.5-.5", "M16 8h.01"],
    x: ["M6 6l12 12", "M18 6L6 18"],
    check: ["M5 12.5l4.5 4.5L19 7.5"],
    alert: ["M12 4l9 16H3L12 4z", "M12 10v4", "M12 17.2v.01"],
    info: ["M12 21a9 9 0 100-18 9 9 0 000 18z", "M12 11v5", "M12 7.8v.01"],
    download: ["M12 4v11", "M7 11l5 5 5-5", "M5 20h14"],
    folder: [
      "M3 7a2 2 0 012-2h4l2 2h8a2 2 0 012 2v8a2 2 0 01-2 2H5a2 2 0 01-2-2V7z",
    ],
    image: [
      "M5 4h14a2 2 0 012 2v12a2 2 0 01-2 2H5a2 2 0 01-2-2V6a2 2 0 012-2z",
      "M3 16l5-5 4 4 3-3 6 6",
      "M9 9h.01",
    ],
    stop: ["M7 7h10v10H7z"],
    layers: ["M12 4l9 5-9 5-9-5 9-5z", "M3 14l9 5 9-5"],
  };
</script>

<svg
  width={size}
  height={size}
  viewBox="0 0 24 24"
  fill="none"
  stroke="currentColor"
  stroke-width="2"
  stroke-linecap="round"
  stroke-linejoin="round"
  aria-hidden="true"
  focusable="false"
>
  {#each PATHS[name] as d (d)}
    <path {d} />
  {/each}
</svg>
