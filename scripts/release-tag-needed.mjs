#!/usr/bin/env node
// Prints `v<version>` when the project version has no git tag yet, and nothing when it is already tagged.
// The version is the one that check-versions.mjs keeps in sync (it fails first when the three files differ).
// Used by the Release workflow to decide whether a push to main must publish a release.
// Usage: node scripts/release-tag-needed.mjs [repo root]
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

/** The tag to create for `version`, or `null` when `existingTags` already has it. */
export function tagNeeded(version, existingTags) {
  if (!/^\d+\.\d+\.\d+([-+][0-9A-Za-z.+-]+)?$/.test(version)) {
    throw new Error(`Not a valid version: ${JSON.stringify(version)}`);
  }
  const tag = `v${version}`;
  return existingTags.includes(tag) ? null : tag;
}

function main() {
  const root = path.resolve(
    process.argv[2] ?? path.join(path.dirname(fileURLToPath(import.meta.url)), ".."),
  );
  const version = JSON.parse(readFileSync(path.join(root, "app/package.json"), "utf8")).version;
  const tags = execFileSync("git", ["tag", "-l"], { cwd: root, encoding: "utf8" })
    .split("\n")
    .map((line) => line.trim())
    .filter(Boolean);
  const tag = tagNeeded(version, tags);
  if (tag) console.log(tag);
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) main();
