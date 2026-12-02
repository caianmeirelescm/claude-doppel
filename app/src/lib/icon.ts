import type { IconSpec } from "./api";

export interface IconDraft {
  kind: "preset" | "custom";
  bg: string;
  star: string;
  imagePath: string;
  /** Already cleaned and valid, or empty. */
  badge: string;
}

export const DEFAULT_COLORS = { bg: "#FAF9F5", star: "#D97757" };

/** The icon spec the backend takes, or `null` while a custom image is not chosen yet. */
export function toSpec(draft: IconDraft): IconSpec | null {
  const badge = draft.badge ? { badge: draft.badge } : {};
  if (draft.kind === "custom") {
    return draft.imagePath
      ? { type: "custom", png_path: draft.imagePath, ...badge }
      : null;
  }
  return { type: "preset", bg: draft.bg, star: draft.star, ...badge };
}

export function fromSpec(spec: IconSpec | undefined): IconDraft {
  if (spec?.type === "custom") {
    return {
      kind: "custom",
      ...DEFAULT_COLORS,
      imagePath: spec.png_path,
      badge: spec.badge ?? "",
    };
  }
  return {
    kind: "preset",
    bg: spec?.bg ?? DEFAULT_COLORS.bg,
    star: spec?.star ?? DEFAULT_COLORS.star,
    imagePath: "",
    badge: spec?.badge ?? "",
  };
}

export const sameColor = (a: string, b: string) =>
  a.toLowerCase() === b.toLowerCase();
