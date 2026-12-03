// Which system the app runs on, for the theme, the words and the rules that differ. What an instance is comes from
// the backend instead (`AppStatus.strategy`).

export type PlatformName = "macos" | "windows";

/** `?platform=windows` or `?platform=macos` picks one in a browser (demos, screenshots). */
export function platformOf(userAgent: string, search = ""): PlatformName {
  const wanted = new URLSearchParams(search).get("platform");
  if (wanted === "macos" || wanted === "windows") return wanted;
  return /\bWindows\b/.test(userAgent) ? "windows" : "macos";
}

export const platform: PlatformName = platformOf(
  typeof navigator === "undefined" ? "" : navigator.userAgent,
  typeof location === "undefined" ? "" : location.search,
);

export const onWindows = platform === "windows";
