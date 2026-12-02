#!/usr/bin/env node
// Regenerates the README screenshots in docs/images/ from the built UI running on the in-memory mock backend
// (made-up data only: no real accounts, paths or certificates). Light theme, 1280x800.
//
// Needs `puppeteer-core` and a Chrome. It is not a dependency of the repository: install it anywhere, for example
//   mkdir /tmp/shots && cd /tmp/shots && npm init -y && npm i puppeteer-core
// and run, from the repository root (after `pnpm -C app build`):
//   PUPPETEER_DIR=/tmp/shots node scripts/screenshots.mjs
// Optional: CHROME_PATH (default: Google Chrome in /Applications). It serves app/dist itself on a random local port.
import http from "node:http";
import { createRequire } from "node:module";
import { existsSync, readFileSync, statSync } from "node:fs";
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
try {
  const page = await browser.newPage();
  await page.setViewport({ width: 1280, height: 800, deviceScaleFactor: 1 });
  await page.emulateMediaFeatures([
    { name: "prefers-color-scheme", value: "light" },
  ]);
  await page.goto(`${base}/?mock=default`, { waitUntil: "networkidle0" });
  await page.waitForSelector("article", { timeout: 10000 });
  await pause(1200);
  await page.screenshot({ path: path.join(out, "instances.png") });

  const [newButton] = await page.$$(
    "xpath/.//button[contains(., 'New instance')]",
  );
  await newButton.click();
  await page.waitForSelector("input[type=text], input:not([type])", {
    timeout: 5000,
  });
  const input = await page.$("input[type=text], input:not([type])");
  await input.type("Work");
  await pause(1200);
  await page.screenshot({ path: path.join(out, "new-instance.png") });
  await page.keyboard.press("Escape");
  await pause(400);

  const [settings] = await page.$$(
    "xpath/.//button[normalize-space()='Settings']",
  );
  await settings.click();
  await page.waitForSelector("h2", { timeout: 5000 });
  await pause(800);
  await page.evaluate(() => {
    const heading = [...document.querySelectorAll("h2")].find((e) =>
      e.textContent.includes("Terminal command"),
    );
    if (heading) heading.closest("section").scrollIntoView({ block: "end" });
  });
  await pause(400);
  await page.screenshot({ path: path.join(out, "settings.png") });
} finally {
  await browser.close();
  server.close();
}
