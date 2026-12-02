#!/usr/bin/env node
// Fails when the version of the Cargo workspace, app/package.json and app/src-tauri/tauri.conf.json differ.
// Usage: node scripts/check-versions.mjs [repo root]
import { readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(
  process.argv[2] ?? path.join(path.dirname(fileURLToPath(import.meta.url)), ".."),
);

function cargoWorkspaceVersion() {
  const text = readFileSync(path.join(root, "Cargo.toml"), "utf8");
  const section = /^\[workspace\.package\]\s*$([\s\S]*?)(?=^\[|(?![\s\S]))/m.exec(text);
  const match = section && /^version\s*=\s*"([^"]+)"/m.exec(section[1]);
  if (!match) throw new Error("Cargo.toml: no version in [workspace.package]");
  return match[1];
}

const json = (file) => JSON.parse(readFileSync(path.join(root, file), "utf8"));

const versions = {
  "Cargo.toml [workspace.package]": cargoWorkspaceVersion(),
  "app/package.json": json("app/package.json").version,
  "app/src-tauri/tauri.conf.json": json("app/src-tauri/tauri.conf.json").version,
};

const distinct = new Set(Object.values(versions));
for (const [file, version] of Object.entries(versions)) {
  console.log(`${version ?? "(missing)"}\t${file}`);
}
if (distinct.size !== 1 || distinct.has(undefined)) {
  console.error("Version mismatch: keep the three versions in sync (see CONTRIBUTING.md, \"Releasing\").");
  process.exit(1);
}
console.log(`OK: all versions are ${[...distinct][0]}`);
