#!/usr/bin/env node
// Prints `v<version>` when the project version has no git tag yet, and nothing when it is already tagged.
// The version is the one that check-versions.mjs keeps in sync (it fails first when the three files differ).
// Used by the Release workflow to decide whether a push to main must publish a release.
//
// It also decides how a release is marked on GitHub ("flags" mode): a version with a prerelease suffix is a
// prerelease and never "latest", and a stable version is "latest" only when no published stable release is newer.
//
// "highest" mode prints the greatest stable tag of a list (nothing when there is none): the publish script uses it
// after publishing to point "latest" at the right release, whatever order parallel publishes finished in.
//
// Usage: node scripts/release-tag-needed.mjs [repo root]
//        printf '%s\n' <published stable tags...> | node scripts/release-tag-needed.mjs flags <version>
//        printf '%s\n' <tags...> | node scripts/release-tag-needed.mjs highest
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const VERSION_RE = /^(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?(?:\+[0-9A-Za-z.-]+)?$/;

/** Splits a semantic version (an optional leading `v` is accepted) or returns `null` when it is not one. */
export function parseVersion(text) {
  const match = VERSION_RE.exec(String(text).replace(/^v/, ""));
  if (!match) return null;
  return {
    core: [Number(match[1]), Number(match[2]), Number(match[3])],
    pre: match[4] === undefined ? [] : match[4].split("."),
  };
}

/** Whether `tag` is a stable semantic version (an optional leading `v`; build metadata such as `+build.7` is fine). */
export function isStable(tag) {
  const parsed = parseVersion(String(tag).trim());
  return parsed !== null && parsed.pre.length === 0;
}

/** Whether `version` has a prerelease suffix (`0.2.0-rc.1`). Build metadata (`+x`) does not count. */
export function isPrerelease(version) {
  const parsed = parseVersion(version);
  if (!parsed) throw new Error(`Not a valid version: ${JSON.stringify(version)}`);
  return parsed.pre.length > 0;
}

function compareIdentifiers(a, b) {
  const numeric = (x) => /^\d+$/.test(x);
  if (numeric(a) && numeric(b)) return Math.sign(Number(a) - Number(b));
  if (numeric(a)) return -1; // numeric identifiers sort before alphanumeric ones
  if (numeric(b)) return 1;
  return a < b ? -1 : a > b ? 1 : 0;
}

/** Semantic-version precedence (semver.org, section 11): -1, 0 or 1. Build metadata is ignored. */
export function compareVersions(a, b) {
  const x = parseVersion(a);
  const y = parseVersion(b);
  if (!x || !y) throw new Error(`Not a valid version: ${JSON.stringify(x ? b : a)}`);
  for (let i = 0; i < 3; i++) {
    if (x.core[i] !== y.core[i]) return x.core[i] < y.core[i] ? -1 : 1;
  }
  if (x.pre.length === 0 || y.pre.length === 0) {
    return x.pre.length === y.pre.length ? 0 : x.pre.length === 0 ? 1 : -1; // a release beats its prereleases
  }
  for (let i = 0; i < Math.max(x.pre.length, y.pre.length); i++) {
    if (x.pre[i] === undefined) return -1;
    if (y.pre[i] === undefined) return 1;
    const c = compareIdentifiers(x.pre[i], y.pre[i]);
    if (c !== 0) return c;
  }
  return 0;
}

/**
 * How `version` is marked on GitHub, given the tags of the releases that are already published.
 * - A prerelease suffix means `prerelease: true` and never `latest`.
 * - A stable version is `latest` only when it is greater than every published stable release. Tags that are not
 *   semantic versions, and prereleases in the list, are ignored (GitHub's "latest" never points at a prerelease).
 */
export function releaseFlags(version, publishedTags) {
  if (isPrerelease(version)) return { prerelease: true, latest: false };
  const newer = publishedTags
    .map((tag) => String(tag).trim())
    .filter(isStable)
    .some((tag) => compareVersions(tag, version) > 0);
  return { prerelease: false, latest: !newer };
}

/**
 * The greatest stable (no prerelease suffix) semantic-version tag of `tags`, as it was written, or `null` when there
 * is none. Tags that are not semantic versions, and prereleases, are ignored.
 */
export function highestStable(tags) {
  let best = null;
  for (const raw of tags) {
    const tag = String(raw).trim();
    if (!isStable(tag)) continue;
    if (best === null || compareVersions(tag, best) > 0) best = tag;
  }
  return best;
}

/** The tag to create for `version`, or `null` when `existingTags` already has it. */
export function tagNeeded(version, existingTags) {
  if (!/^\d+\.\d+\.\d+([-+][0-9A-Za-z.+-]+)?$/.test(version)) {
    throw new Error(`Not a valid version: ${JSON.stringify(version)}`);
  }
  const tag = `v${version}`;
  return existingTags.includes(tag) ? null : tag;
}

function flags() {
  const version = (process.argv[3] ?? "").replace(/^v/, "");
  if (!parseVersion(version)) {
    console.error("Usage: <published stable tags, one per line on stdin> | node scripts/release-tag-needed.mjs flags <version>");
    process.exit(2);
  }
  const tags = readFileSync(0, "utf8").split("\n").filter((line) => line.trim() !== "");
  const result = releaseFlags(version, tags);
  console.log(`prerelease=${result.prerelease}`);
  console.log(`latest=${result.latest}`);
}

function highest() {
  const tags = readFileSync(0, "utf8").split("\n").filter((line) => line.trim() !== "");
  const tag = highestStable(tags);
  if (tag !== null) console.log(tag);
}

function main() {
  if (process.argv[2] === "flags") return flags();
  if (process.argv[2] === "highest") return highest();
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
