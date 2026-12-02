import { mount } from "svelte";
import "./app.css";
import "./styles/theme-macos.css";
import App from "./App.svelte";
import { initWindowChrome } from "./lib/chrome";

const target = document.getElementById("app");
if (!target) {
  throw new Error("Missing #app mount point");
}

initWindowChrome();
const app = mount(App, { target });

export default app;
