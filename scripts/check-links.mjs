#!/usr/bin/env node
// Checks that every relative link in the Markdown files of the repository points at an existing file or folder.
// External links (http, https, mailto) and anchors alone are not checked. Usage: node scripts/check-links.mjs
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const skip = new Set(["node_modules", "target", ".git", ".worktrees", "dist"]);

function* markdownFiles(dir) {
  for (const name of readdirSync(dir)) {
    if (skip.has(name)) continue;
    const full = path.join(dir, name);
    if (statSync(full).isDirectory()) yield* markdownFiles(full);
    else if (name.endsWith(".md")) yield full;
  }
}

const link = /\[[^\]]*\]\(([^)\s]+)(?:\s+"[^"]*")?\)/g;
let checked = 0;
const broken = [];
for (const file of markdownFiles(root)) {
  // Links inside code fences are examples, not links.
  const text = readFileSync(file, "utf8").replace(/```[\s\S]*?```/g, "");
  for (const [, target] of text.matchAll(link)) {
    if (/^(https?:|mailto:|#)/.test(target)) continue;
    const [pathPart] = target.split("#");
    if (!pathPart) continue;
    checked += 1;
    const resolved = path.resolve(path.dirname(file), decodeURIComponent(pathPart));
    if (!existsSync(resolved)) broken.push(`${path.relative(root, file)}: ${target}`);
  }
}
for (const item of broken) console.error(`broken link: ${item}`);
console.log(`${checked} relative links checked, ${broken.length} broken`);
process.exit(broken.length ? 1 : 0);
