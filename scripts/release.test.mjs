// Run with: node --test scripts/release.test.mjs
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { test } from "node:test";
import { changelogSection } from "./release-notes.mjs";
import { tagNeeded } from "./release-tag-needed.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));

test("tagNeeded: no tag yet", () => {
  assert.equal(tagNeeded("0.1.0", []), "v0.1.0");
  assert.equal(tagNeeded("0.1.0", ["v0.0.9", "other"]), "v0.1.0");
});

test("tagNeeded: already tagged", () => {
  assert.equal(tagNeeded("0.1.0", ["v0.1.0"]), null);
});

test("tagNeeded: rejects a bad version", () => {
  assert.throws(() => tagNeeded("", []));
  assert.throws(() => tagNeeded("v0.1.0", []));
  assert.throws(() => tagNeeded("1.0", []));
});

test("release-tag-needed.mjs reads package.json and git tags", () => {
  const dir = mkdtempSync(path.join(tmpdir(), "doppel-tag-"));
  try {
    const git = (...args) => execFileSync("git", args, { cwd: dir, stdio: "pipe" });
    git("init", "-q");
    git("-c", "user.name=t", "-c", "user.email=t@example.com", "commit", "-q", "--allow-empty", "-m", "x");
    mkdirSync(path.join(dir, "app"));
    writeFileSync(path.join(dir, "app/package.json"), JSON.stringify({ version: "0.1.0" }));
    const run = () =>
      execFileSync("node", [path.join(here, "release-tag-needed.mjs"), dir], { encoding: "utf8" });
    assert.equal(run(), "v0.1.0\n");
    git("tag", "v0.1.0");
    assert.equal(run(), "");
    writeFileSync(path.join(dir, "app/package.json"), JSON.stringify({ version: "0.2.0" }));
    assert.equal(run(), "v0.2.0\n");
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

const changelog = `# Changelog

## [Unreleased]

## [0.2.0] — 2027-01-01

### Fixed

- Two.

## [0.1.0] — 2026-12-02

First public version.

### Added

- One.
`;

test("changelogSection: finds a version, stops at the next heading", () => {
  assert.equal(changelogSection(changelog, "0.2.0"), "### Fixed\n\n- Two.");
  assert.equal(changelogSection(changelog, "0.1.0"), "First public version.\n\n### Added\n\n- One.");
});

test("changelogSection: empty for a missing or empty section", () => {
  assert.equal(changelogSection(changelog, "0.3.0"), "");
  assert.equal(changelogSection(changelog, "0.1"), "");
  assert.equal(changelogSection(changelog, "Unreleased"), "");
});
