// Run with: node --test scripts/release.test.mjs
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { test } from "node:test";
import { changelogSection } from "./release-notes.mjs";
import {
  compareVersions,
  highestStable,
  isPrerelease,
  isStable,
  parseVersion,
  releaseFlags,
  tagNeeded,
} from "./release-tag-needed.mjs";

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

test("parseVersion / isPrerelease", () => {
  assert.equal(parseVersion("1.2"), null);
  assert.equal(parseVersion("x1.2.3"), null);
  assert.deepEqual(parseVersion("v1.2.3").core, [1, 2, 3]);
  assert.deepEqual(parseVersion("1.2.3-rc.1+build.5").pre, ["rc", "1"]);
  assert.equal(isPrerelease("0.1.0"), false);
  assert.equal(isPrerelease("v0.1.0+build.7"), false);
  assert.equal(isPrerelease("0.2.0-rc.1"), true);
  assert.equal(isPrerelease("1.0.0-0"), true);
  assert.throws(() => isPrerelease("nope"));
});

test("compareVersions follows semver precedence", () => {
  // The ordering from semver.org, section 11.
  const ordered = [
    "1.0.0-alpha",
    "1.0.0-alpha.1",
    "1.0.0-alpha.beta",
    "1.0.0-beta",
    "1.0.0-beta.2",
    "1.0.0-beta.11",
    "1.0.0-rc.1",
    "1.0.0",
    "1.0.1",
    "1.1.0",
    "2.0.0",
    "10.0.0",
  ];
  for (let i = 0; i < ordered.length; i++) {
    for (let j = 0; j < ordered.length; j++) {
      assert.equal(compareVersions(ordered[i], ordered[j]), Math.sign(i - j), `${ordered[i]} vs ${ordered[j]}`);
    }
  }
  assert.equal(compareVersions("v1.2.3", "1.2.3+build"), 0, "a leading v and build metadata are ignored");
  assert.equal(compareVersions("0.9.0", "0.10.0"), -1, "numbers, not strings");
  assert.throws(() => compareVersions("1.0", "1.0.0"));
});

test("releaseFlags: a prerelease is never latest", () => {
  assert.deepEqual(releaseFlags("0.2.0-rc.1", []), { prerelease: true, latest: false });
  assert.deepEqual(releaseFlags("0.2.0-rc.1", ["v0.1.0"]), { prerelease: true, latest: false });
  assert.deepEqual(releaseFlags("9.0.0-beta.1", ["v1.0.0"]), { prerelease: true, latest: false });
});

test("releaseFlags: the first stable release is latest", () => {
  assert.deepEqual(releaseFlags("0.1.0", []), { prerelease: false, latest: true });
  assert.deepEqual(releaseFlags("0.1.0", ["not-a-version", "nightly"]), { prerelease: false, latest: true });
});

test("releaseFlags: a stable release is latest only if it is the greatest", () => {
  assert.deepEqual(releaseFlags("0.2.0", ["v0.1.0"]), { prerelease: false, latest: true });
  assert.deepEqual(releaseFlags("0.10.0", ["v0.9.0", "v0.2.0"]), { prerelease: false, latest: true });
  // An older patch of an older line (a backport) must not take "latest" away from a newer release.
  assert.deepEqual(releaseFlags("0.1.1", ["v0.1.0", "v0.2.0"]), { prerelease: false, latest: false });
  assert.deepEqual(releaseFlags("1.9.9", ["v2.0.0"]), { prerelease: false, latest: false });
});

test("releaseFlags: published prereleases do not count against a stable release", () => {
  // 0.2.0 stable is newer than its own 0.2.0-rc.1, and an rc of a later version is not a stable release.
  assert.deepEqual(releaseFlags("0.2.0", ["v0.2.0-rc.1", "v0.1.0"]), { prerelease: false, latest: true });
  assert.deepEqual(releaseFlags("0.2.0", ["v0.3.0-rc.1"]), { prerelease: false, latest: true });
});

test("release-tag-needed.mjs flags: reads tags on stdin and prints the two flags", () => {
  const script = path.join(here, "release-tag-needed.mjs");
  const run = (version, tags) =>
    execFileSync("node", [script, "flags", version], {
      encoding: "utf8",
      input: tags.map((t) => `${t}\n`).join(""),
    });
  assert.equal(run("0.1.0", []), "prerelease=false\nlatest=true\n");
  assert.equal(run("v0.2.0-rc.1", ["v0.1.0"]), "prerelease=true\nlatest=false\n");
  assert.equal(run("0.1.1", ["v0.1.0", "v0.2.0"]), "prerelease=false\nlatest=false\n");
  assert.throws(() => execFileSync("node", [script, "flags", "bad"], { input: "", stdio: "pipe" }));
});

test("highestStable: the greatest stable tag, ignoring prereleases and junk", () => {
  assert.equal(highestStable([]), null);
  assert.equal(highestStable(["v0.3.0-rc.1", "nightly"]), null);
  assert.equal(highestStable(["v1.0.0", "v1.2.0", "v1.1.0"]), "v1.2.0");
  assert.equal(highestStable(["v0.9.0", "v0.10.0", "v0.2.0"]), "v0.10.0");
  assert.equal(highestStable(["v1.0.0", "v2.0.0-rc.1", "junk", ""]), "v1.0.0");
});

test("release-tag-needed.mjs highest: reads tags on stdin and prints the greatest stable one", () => {
  const script = path.join(here, "release-tag-needed.mjs");
  const run = (tags) =>
    execFileSync("node", [script, "highest"], { encoding: "utf8", input: tags.map((t) => `${t}\n`).join("") });
  assert.equal(run(["v1.0.0", "v1.2.0", "v1.1.0"]), "v1.2.0\n");
  assert.equal(run(["v1.0.0", "v1.0.0"]), "v1.0.0\n");
  assert.equal(run(["v1.0.0-rc.1"]), "");
  assert.equal(run([]), "");
});

test("isStable / highestStable: build metadata is still a stable version", () => {
  assert.equal(isStable("v1.1.0+build.7"), true);
  assert.equal(isStable("1.1.0"), true);
  assert.equal(isStable("v1.1.0-rc.1"), false);
  assert.equal(isStable("v1.1.0-rc.1+build.7"), false);
  assert.equal(isStable("nightly"), false);
  assert.equal(highestStable(["v1.0.0", "v1.1.0+build.7"]), "v1.1.0+build.7");
  assert.equal(highestStable(["v1.1.0+build.7", "v1.0.0", "v1.2.0-rc.1"]), "v1.1.0+build.7");
  assert.deepEqual(releaseFlags("1.1.0+build.7", ["v1.0.0"]), { prerelease: false, latest: true });
});
