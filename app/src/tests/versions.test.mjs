// @vitest-environment node
// Runs scripts/check-versions.mjs: the Cargo workspace, package.json and tauri.conf.json must share one version.
// Plain .mjs on purpose: the app has no Node type definitions.
import { execFileSync } from "node:child_process";
import {
  cpSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { describe, expect, it } from "vitest";

const repo = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "../../..",
);
const script = path.join(repo, "scripts/check-versions.mjs");

const run = (root) => {
  try {
    return {
      code: 0,
      out: execFileSync("node", [script, root], { encoding: "utf8" }),
    };
  } catch (error) {
    return { code: error.status, out: String(error.stderr) };
  }
};

describe("version sync", () => {
  it("the Cargo workspace, package.json and tauri.conf.json have the same version", () => {
    const result = run(repo);
    expect(result.out).toContain("OK: all versions are");
    expect(result.code).toBe(0);
  });

  it("fails when one of them differs", () => {
    const tmp = mkdtempSync(path.join(tmpdir(), "doppel-versions-"));
    try {
      mkdirSync(path.join(tmp, "app/src-tauri"), { recursive: true });
      cpSync(path.join(repo, "Cargo.toml"), path.join(tmp, "Cargo.toml"));
      cpSync(
        path.join(repo, "app/package.json"),
        path.join(tmp, "app/package.json"),
      );
      const conf = JSON.parse(
        readFileSync(path.join(repo, "app/src-tauri/tauri.conf.json"), "utf8"),
      );
      conf.version = "9.9.9";
      writeFileSync(
        path.join(tmp, "app/src-tauri/tauri.conf.json"),
        JSON.stringify(conf),
      );

      const result = run(tmp);
      expect(result.code).toBe(1);
      expect(result.out).toContain("Version mismatch");
    } finally {
      rmSync(tmp, { recursive: true, force: true });
    }
  });
});
