// Builds `doppel` (CLI) and `doppel-launcher` with cargo and copies them to
// `src-tauri/binaries/<name>-<target-triple>`, where `bundle.externalBin` expects them.
//
//   pnpm -C app sidecars [--debug] [--target <triple>]
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync } from "node:fs";
import path from "node:path";

import {
  binariesDir,
  exeSuffix,
  repoRoot,
  sidecarFile,
  sidecars,
  targetTriple,
} from "./lib.mjs";

const args = process.argv.slice(2);
const debug = args.includes("--debug");
const targetFlag = args.indexOf("--target");
const triple = targetTriple(targetFlag >= 0 ? args[targetFlag + 1] : undefined);
const profile = debug ? "debug" : "release";

const cargoArgs = [
  "build",
  ...(debug ? [] : ["--release"]),
  "--target",
  triple,
];
for (const { pkg } of sidecars) cargoArgs.push("-p", pkg);
console.log(`cargo ${cargoArgs.join(" ")}`);
execFileSync("cargo", cargoArgs, { cwd: repoRoot, stdio: "inherit" });

const metadata = JSON.parse(
  execFileSync("cargo", ["metadata", "--format-version", "1", "--no-deps"], {
    cwd: repoRoot,
    encoding: "utf8",
    maxBuffer: 64 * 1024 * 1024,
  }),
);
const outDir = path.join(metadata.target_directory, triple, profile);

mkdirSync(binariesDir, { recursive: true });
for (const { name } of sidecars) {
  const from = path.join(outDir, `${name}${exeSuffix(triple)}`);
  const to = sidecarFile(name, triple);
  copyFileSync(from, to);
  console.log(
    `${path.relative(repoRoot, from)} -> ${path.relative(repoRoot, to)}`,
  );
}
