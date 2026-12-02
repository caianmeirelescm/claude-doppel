#!/usr/bin/env node
// Regenerates the README screenshots in docs/images/ from the built UI running on the in-memory mock backend
// (made-up data only: no real accounts, paths or certificates). Light theme, 1280x800.
//
// With `--review` it instead writes a full review set (light/dark, sheets, dialogs, reduced transparency, increased
// contrast, minimum window size, ...) at 1280x800 @2x into <system temp dir>/doppel-glass-shots/ and prints the path.
// In a browser there is no OS material behind the sidebar: the theme falls back to its own glass over a neutral
// gradient, which is what these images show.
//
// Needs `puppeteer-core` and a Chrome. It is not a dependency of the repository: install it anywhere, for example
//   mkdir /tmp/shots && cd /tmp/shots && npm init -y && npm i puppeteer-core
// and run, from the repository root (after `pnpm -C app build`):
//   PUPPETEER_DIR=/tmp/shots node scripts/screenshots.mjs [--review] [name ...]
// Optional: CHROME_PATH (default: Google Chrome in /Applications). It serves app/dist itself on a random local port.
import http from "node:http";
import { createRequire } from "node:module";
import { existsSync, mkdirSync, readFileSync, statSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const dist = path.join(root, "app", "dist");
const out = path.join(root, "docs", "images");
const chrome =
  process.env.CHROME_PATH ??
  "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
const require = createRequire(
  path.join(process.env.PUPPETEER_DIR ?? root, "noop.js"),
);
const puppeteer = require("puppeteer-core");

if (!existsSync(path.join(dist, "index.html"))) {
  console.error("app/dist is empty: run `pnpm -C app build` first.");
  process.exit(1);
}

const types = {
  ".html": "text/html",
  ".js": "text/javascript",
  ".css": "text/css",
  ".png": "image/png",
  ".svg": "image/svg+xml",
};
const server = http.createServer((req, res) => {
  let p = decodeURIComponent(new URL(req.url, "http://x").pathname);
  if (p === "/") p = "/index.html";
  const file = path.join(dist, p);
  if (!file.startsWith(dist) || !existsSync(file) || !statSync(file).isFile()) {
    res.writeHead(404);
    res.end();
    return;
  }
  res.writeHead(200, {
    "content-type": types[path.extname(file)] ?? "application/octet-stream",
  });
  res.end(readFileSync(file));
});
await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
const base = `http://127.0.0.1:${server.address().port}`;
const pause = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

const review = process.argv.includes("--review");
const browser = await puppeteer.launch({
  executablePath: chrome,
  headless: true,
  args: [
    "--no-first-run",
    "--no-default-browser-check",
    "--disable-extensions",
    "--hide-scrollbars",
  ],
});

/** Opens the mock app with the given media preferences. */
async function open({
  w = 1280,
  h = 800,
  scale = 1,
  dark = false,
  reduce = false,
  contrast = false,
  mock = "default",
} = {}) {
  const page = await browser.newPage();
  await page.setViewport({ width: w, height: h, deviceScaleFactor: scale });
  const features = [
    { name: "prefers-color-scheme", value: dark ? "dark" : "light" },
  ];
  if (reduce) {
    features.push({ name: "prefers-reduced-transparency", value: "reduce" });
  }
  if (contrast) features.push({ name: "prefers-contrast", value: "more" });
  const client = await page.createCDPSession();
  await client.send("Emulation.setEmulatedMedia", { features });
  await page.goto(`${base}/?mock=${mock}`, { waitUntil: "networkidle0" });
  await pause(1000);
  return page;
}
const click = async (page, xpath) => {
  const [el] = await page.$$(`xpath/${xpath}`);
  await el.click();
};
const NEW = ".//header//button[contains(., 'New instance')]";
const typeName = async (page) => {
  await page.waitForSelector("input:not([type])", { timeout: 5000 });
  await (await page.$("input:not([type])")).type("Work");
  await pause(1000);
};
const openSettings = async (page) => {
  await click(page, ".//button[normalize-space()='Settings']");
  await page.waitForSelector("h2", { timeout: 5000 });
  await pause(800);
};

const docs = {
  async instances(shot) {
    const page = await open();
    await shot(page, "instances");
    await page.close();
  },
  async "new-instance"(shot) {
    const page = await open();
    await click(page, NEW);
    await typeName(page);
    await shot(page, "new-instance");
    await page.close();
  },
  async settings(shot) {
    const page = await open();
    await openSettings(page);
    await shot(page, "settings");
    await page.close();
  },
};

const reviewSet = {
  async "instances-light"(shot) {
    const page = await open({ scale: 2 });
    await shot(page, "instances-light");
    await page.close();
  },
  async "instances-dark"(shot) {
    const page = await open({ scale: 2, dark: true });
    await shot(page, "instances-dark");
    await page.close();
  },
  async "create-sheet-light"(shot) {
    const page = await open({ scale: 2 });
    await click(page, NEW);
    await typeName(page);
    await shot(page, "create-sheet-light");
    await page.close();
  },
  async "create-sheet-dark"(shot) {
    const page = await open({ scale: 2, dark: true });
    await click(page, NEW);
    await typeName(page);
    await shot(page, "create-sheet-dark");
    await page.close();
  },
  async "signin-dialog"(shot) {
    const page = await open({ scale: 2 });
    await click(page, "(.//button[@aria-label='Sign in'])[1]");
    await pause(900);
    await shot(page, "signin-dialog");
    await page.close();
  },
  async settings(shot) {
    const page = await open({ scale: 2 });
    await openSettings(page);
    await shot(page, "settings");
    await page.close();
  },
  async "settings-dark"(shot) {
    const page = await open({ scale: 2, dark: true });
    await openSettings(page);
    await shot(page, "settings-dark");
    await page.close();
  },
  async about(shot) {
    const page = await open({ scale: 2 });
    await click(page, ".//button[normalize-space()='About']");
    await pause(600);
    await shot(page, "about");
    await page.close();
  },
  async welcome(shot) {
    const page = await open({ scale: 2, mock: "claude-missing" });
    await shot(page, "welcome");
    await page.close();
  },
  async "welcome-dark"(shot) {
    const page = await open({ scale: 2, mock: "claude-missing", dark: true });
    await shot(page, "welcome-dark");
    await page.close();
  },
  async "empty-state"(shot) {
    const page = await open({ scale: 2, mock: "empty" });
    await shot(page, "empty-state");
    await page.close();
  },
  async "reduced-transparency"(shot) {
    const page = await open({ scale: 2, reduce: true });
    await shot(page, "reduced-transparency");
    await click(page, NEW);
    await pause(700);
    await shot(page, "reduced-transparency-sheet");
    await page.close();
  },
  async "increased-contrast"(shot) {
    const page = await open({ scale: 2, contrast: true });
    await shot(page, "increased-contrast");
    await page.close();
  },
  async "window-inactive"(shot) {
    const page = await open({ scale: 2 });
    await page.evaluate(() =>
      document.documentElement.classList.add("window-inactive"),
    );
    await pause(300);
    await shot(page, "window-inactive");
    await page.close();
  },
  async "min-window"(shot) {
    const page = await open({ scale: 2, w: 720, h: 520 });
    await shot(page, "min-window");
    await click(page, NEW);
    await pause(700);
    await shot(page, "min-window-sheet");
    await page.close();
  },
};

try {
  const outDir = review ? path.join(os.tmpdir(), "doppel-glass-shots") : out;
  mkdirSync(outDir, { recursive: true });
  const shot = (page, name) =>
    page.screenshot({ path: path.join(outDir, `${name}.png`) });
  const only = process.argv.slice(2).filter((a) => !a.startsWith("--"));
  for (const [name, job] of Object.entries(review ? reviewSet : docs)) {
    if (only.length === 0 || only.includes(name)) await job(shot);
  }
  console.log(`Screenshots written to ${outDir}`);
} finally {
  await browser.close();
  server.close();
}
