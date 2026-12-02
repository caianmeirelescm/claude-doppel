// Shared helpers of the build scripts: where the sidecars go and how they are named.
import { execFileSync } from "node:child_process";
import { existsSync, statSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

export const appDir = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "..",
);
export const repoRoot = path.resolve(appDir, "..");
export const binariesDir = path.join(appDir, "src-tauri", "binaries");
export const bundleConfig = path.join(
  appDir,
  "src-tauri",
  "tauri.bundle.conf.json",
);

/** The binaries that ship inside the app: [cargo package, file name]. */
export const sidecars = [
  { pkg: "doppel-cli", name: "doppel" },
  { pkg: "doppel-launcher", name: "doppel-launcher" },
];

/** The Rust target triple to build for: `--target`, Tauri's own variable, or the host. */
export function targetTriple(explicit) {
  if (explicit) return explicit;
  if (process.env.TAURI_ENV_TARGET_TRIPLE)
    return process.env.TAURI_ENV_TARGET_TRIPLE;
  const out = execFileSync("rustc", ["-vV"], { encoding: "utf8" });
  const host = /^host: (.+)$/m.exec(out);
  if (!host) throw new Error("cannot read the host triple from `rustc -vV`");
  return host[1].trim();
}

export function exeSuffix(triple) {
  return triple.includes("windows") ? ".exe" : "";
}

/** `binaries/<name>-<triple>[.exe]`, the name Tauri looks for. */
export function sidecarFile(name, triple) {
  return path.join(binariesDir, `${name}-${triple}${exeSuffix(triple)}`);
}

/** Fails with a helpful message when a sidecar was not built (or is an empty placeholder). */
export function assertSidecars(triple) {
  const missing = sidecars
    .map(({ name }) => sidecarFile(name, triple))
    .filter((file) => !existsSync(file) || statSync(file).size === 0);
  if (missing.length > 0) {
    const list = missing
      .map((file) => `  ${path.relative(appDir, file)}`)
      .join("\n");
    throw new Error(
      `missing sidecar binaries:\n${list}\nRun \`pnpm -C app sidecars\` first.`,
    );
  }
}
