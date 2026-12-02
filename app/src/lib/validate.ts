// Client-side checks that mirror the backend rules, so the form can say what is wrong before a build starts.
// The backend stays the authority: its `invalid` errors are shown too.

import { strings } from "./strings";

export const MAX_NAME_CHARS = 40;
export const MAX_BADGE_CHARS = 2;

/** Whether the app runs on Windows, where a name must also be a valid file name. */
const onWindows = () => /\bWindows\b/.test(navigator.userAgent);

// Device names, with or without an extension (the superscript digits count as the plain ones).
const WINDOWS_DEVICE =
  /^(con|prn|aux|nul|conin\$|conout\$|(com|lpt)[1-9¹²³])\s*(\.|$)/i;

/** `null` when the name is acceptable. */
export function nameError(raw: string, windows = onWindows()): string | null {
  const name = raw.trim();
  if (name === "") return strings.form.nameEmpty;
  if ([...name].length > MAX_NAME_CHARS) return strings.form.nameTooLong;
  if (windows && /[<>:"/\\|?*]|\p{Cc}/u.test(name)) {
    return strings.form.nameForbiddenWindows;
  }
  if (/[/:\\]|\p{Cc}/u.test(name)) return strings.form.nameForbidden;
  if (name.startsWith(".")) return strings.form.nameLeadingDot;
  if (name.toLowerCase() === "claude") return strings.form.nameReserved;
  if (windows && name.endsWith(".")) return strings.form.nameTrailingDot;
  if (windows && WINDOWS_DEVICE.test(name)) return strings.form.nameDevice;
  return null;
}

/** `null` when the badge is empty or 1-2 letters/digits. */
export function badgeError(raw: string): string | null {
  if (raw === "") return null;
  return /^[\p{L}\p{N}]{1,2}$/u.test(raw) ? null : strings.form.badgeInvalid;
}

/** Keeps only letters and digits, at most two, upper case. */
export function cleanBadge(raw: string): string {
  return [...raw.replace(/[^\p{L}\p{N}]/gu, "").toUpperCase()]
    .slice(0, MAX_BADGE_CHARS)
    .join("");
}

/** The last path component, for "Image: logo.png". */
export const fileName = (path: string): string =>
  path.split(/[\\/]/).filter(Boolean).pop() ?? path;
