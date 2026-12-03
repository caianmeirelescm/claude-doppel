import { mount } from "svelte";
import "./app.css";
import App from "./App.svelte";
import { initWindowChrome } from "./lib/chrome";
import { onWindows, platform } from "./lib/platform";

async function start() {
  const target = document.getElementById("app");
  if (!target) {
    throw new Error("Missing #app mount point");
  }
  document.documentElement.dataset.platform = platform;
  // The theme comes before the first paint, and after app.css.
  if (onWindows) await import("./styles/theme-windows.css");
  else await import("./styles/theme-macos.css");
  initWindowChrome();
  mount(App, { target });
}

void start();
