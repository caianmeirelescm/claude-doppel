// Window chrome state, kept as classes on <html> so the theme files can style it without touching components:
//   .native-vibrancy   the OS draws a real material behind the sidebar (Tauri on macOS): the sidebar is transparent
//   .in-browser        no Tauri (browser, mock mode): the theme draws stand-in window controls
//   .window-inactive   the window is not focused: shadows, tints and the accent are softened, like a system window

import * as api from "./api";

export const VIBRANCY_CLASS = "native-vibrancy";
export const INACTIVE_CLASS = "window-inactive";
export const BROWSER_CLASS = "in-browser";

export function setVibrancy(active: boolean, root = document.documentElement) {
  root.classList.toggle(VIBRANCY_CLASS, active);
}

export function setWindowFocused(
  focused: boolean,
  root = document.documentElement,
) {
  root.classList.toggle(INACTIVE_CLASS, !focused);
}

/** Starts tracking the window material and focus. Returns a function that stops it. */
export function initWindowChrome(root = document.documentElement) {
  let stop: (() => void) | undefined;
  let disposed = false;

  root.classList.toggle(BROWSER_CLASS, !api.inTauri());
  setWindowFocused(document.hasFocus(), root);
  void api.windowVibrancy().then((active) => setVibrancy(active, root));
  void api
    .onWindowFocus((focused) => setWindowFocused(focused, root))
    .then((unlisten) => {
      if (disposed) unlisten();
      else stop = unlisten;
    });

  return () => {
    disposed = true;
    stop?.();
  };
}
