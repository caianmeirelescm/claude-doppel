#!/usr/bin/env node
// Prints the CHANGELOG.md section of one version (without its heading), for the release notes.
// Prints nothing, and exits 0, when there is no such section or it is empty, so the caller can fall back to
// generated notes. Usage: node scripts/release-notes.mjs <version> [path to CHANGELOG.md]
import { readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

/** The body of the `## [<version>] ...` section of a Keep a Changelog file, trimmed, or "". */
export function changelogSection(text, version) {
  const lines = text.replace(/\r\n/g, "\n").split("\n");
  const escaped = version.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const heading = new RegExp(`^## \\[?v?${escaped}\\]?(\\s|$)`);
  const start = lines.findIndex((line) => heading.test(line));
  if (start === -1) return "";
  let end = lines.findIndex((line, i) => i > start && /^## /.test(line));
  if (end === -1) end = lines.length;
  return lines
    .slice(start + 1, end)
    .join("\n")
    .trim();
}

function main() {
  const version = process.argv[2];
  if (!version) {
    console.error("Usage: node scripts/release-notes.mjs <version> [CHANGELOG.md]");
    process.exit(2);
  }
  const file =
    process.argv[3] ??
    path.join(path.dirname(fileURLToPath(import.meta.url)), "..", "CHANGELOG.md");
  const section = changelogSection(readFileSync(file, "utf8"), version.replace(/^v/, ""));
  if (section) console.log(section);
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) main();
