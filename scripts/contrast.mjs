#!/usr/bin/env node
// Measures WCAG contrast of the main labels on the built UI (mock backend), in light and dark, for the default
// theme and for the "increased contrast" preference. The background is sampled from rendered pixels next to the text
// (inside the element, outside the glyphs), so glass, gradients and tints are included; the text colour is the
// computed colour composited over that background. The worst ratio of the sampled points is reported.
//
// Same setup as screenshots.mjs (puppeteer-core, Chrome):
//   PUPPETEER_DIR=/tmp/shots node scripts/contrast.mjs
import http from "node:http";
import { createRequire } from "node:module";
import { existsSync, readFileSync, statSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const dist = path.join(root, "app", "dist");
const chrome =
  process.env.CHROME_PATH ??
  "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
const require = createRequire(
  path.join(process.env.PUPPETEER_DIR ?? root, "noop.js"),
);
const puppeteer = require("puppeteer-core");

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

// [label, selector of the element whose colour is the text colour, selector of the box used to sample the background]
const targets = [
  [
    "Sidebar label (selected)",
    ".side-item[aria-current] .label",
    ".side-item[aria-current]",
  ],
  [
    "Sidebar label",
    ".side-item:not([aria-current]) .label",
    ".side-item:not([aria-current])",
  ],
  ["Sidebar count", ".side-count", ".side-item[aria-current]"],
  ["Toolbar title", ".toolbar h1", ".toolbar"],
  ["Toolbar subtitle", ".toolbar .subtitle", ".toolbar"],
  [
    "Toolbar button (Update all)",
    ".tool.collapsible .tool-text",
    ".tool.collapsible",
  ],
  [
    "Toolbar prominent (New instance)",
    ".tool-prominent.main",
    ".tool-prominent.main",
  ],
  ["Card title", ".card .name", ".card"],
  ["Card secondary text", ".card .version", ".card"],
  ["Card button", ".card .actions .btn", ".card .actions .btn"],
  ["Status chip (up to date)", ".chip.ok", ".chip.ok"],
  ["Status chip (update)", ".chip.warn", ".chip.warn"],
];

const parse = (css) => {
  const m = css.match(/rgba?\(([^)]+)\)/);
  const [r, g, b, a = 1] = m[1]
    .split(/[ ,/]+/)
    .filter(Boolean)
    .map(Number);
  return { r, g, b, a };
};
const lum = ({ r, g, b }) => {
  const f = (v) => {
    const s = v / 255;
    return s <= 0.03928 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b);
};
const ratio = (a, b) => {
  const [hi, lo] = [lum(a), lum(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
};

const browser = await puppeteer.launch({
  executablePath: chrome,
  headless: true,
  args: ["--no-first-run", "--disable-extensions", "--hide-scrollbars"],
});
const rows = [];
try {
  for (const [mode, dark, more] of [
    ["light", false, false],
    ["dark", true, false],
    ["light, increased contrast", false, true],
    ["dark, increased contrast", true, true],
  ]) {
    const page = await browser.newPage();
    await page.setViewport({ width: 1280, height: 800, deviceScaleFactor: 1 });
    const features = [
      { name: "prefers-color-scheme", value: dark ? "dark" : "light" },
    ];
    if (more) features.push({ name: "prefers-contrast", value: "more" });
    await (
      await page.createCDPSession()
    ).send("Emulation.setEmulatedMedia", {
      features,
    });
    await page.goto(`${base}/?mock=default`, { waitUntil: "networkidle0" });
    await pause(800);
    const png = await page.screenshot({ encoding: "base64" });
    const samples = await page.evaluate(
      async (shot, list) => {
        const img = new Image();
        img.src = `data:image/png;base64,${shot}`;
        await img.decode();
        const canvas = document.createElement("canvas");
        canvas.width = img.width;
        canvas.height = img.height;
        const ctx = canvas.getContext("2d");
        ctx.drawImage(img, 0, 0);
        return list.map(([label, textSel, boxSel]) => {
          const text = document.querySelector(textSel);
          const box = document.querySelector(boxSel);
          if (!text || !box) return { label, missing: true };
          const r = box.getBoundingClientRect();
          const points = [
            [r.left + 3, r.top + r.height / 2],
            [r.right - 3, r.top + r.height / 2],
            [r.left + r.width / 2, r.top + 3],
            [r.left + r.width / 2, r.bottom - 3],
          ];
          const bgs = points.map(([x, y]) => {
            const d = ctx.getImageData(Math.round(x), Math.round(y), 1, 1).data;
            return { r: d[0], g: d[1], b: d[2], a: 1 };
          });
          return { label, color: getComputedStyle(text).color, bgs };
        });
      },
      png,
      targets,
    );
    for (const s of samples) {
      if (s.missing) {
        rows.push([mode, s.label, "n/a"]);
        continue;
      }
      const fg = parse(s.color);
      const worst = Math.min(
        ...s.bgs.map((bg) =>
          ratio(
            {
              r: fg.r * fg.a + bg.r * (1 - fg.a),
              g: fg.g * fg.a + bg.g * (1 - fg.a),
              b: fg.b * fg.a + bg.b * (1 - fg.a),
            },
            bg,
          ),
        ),
      );
      rows.push([mode, s.label, worst.toFixed(2)]);
    }
    await page.close();
  }
} finally {
  await browser.close();
  server.close();
}
for (const [mode, label, value] of rows) {
  console.log(`${mode.padEnd(26)} ${label.padEnd(36)} ${value}:1`);
}
