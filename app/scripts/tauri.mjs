// Runs the Tauri CLI. For `tauri build` it also merges `tauri.bundle.conf.json`, which declares the sidecars
// (`bundle.externalBin`). They are not in `tauri.conf.json`: cargo checks that declared sidecars exist at build
// time, and `cargo clippy/test --workspace` must work on a checkout where they were never built.
import { spawnSync } from "node:child_process";
import path from "node:path";

import { appDir, assertSidecars, bundleConfig, targetTriple } from "./lib.mjs";

const args = process.argv.slice(2);
if (args[0] === "build") {
  const own = args.some(
    (a) => a === "-c" || a === "--config" || a.startsWith("--config="),
  );
  const targetFlag = args.findIndex((a) => a === "-t" || a === "--target");
  const triple = targetTriple(
    targetFlag >= 0 ? args[targetFlag + 1] : undefined,
  );
  try {
    assertSidecars(triple);
  } catch (error) {
    console.error(error.message);
    process.exit(1);
  }
  if (!own) args.splice(1, 0, "--config", bundleConfig);
}

const windows = process.platform === "win32";
const bin = path.join(
  appDir,
  "node_modules",
  ".bin",
  windows ? "tauri.cmd" : "tauri",
);
const result = spawnSync(bin, args, {
  cwd: appDir,
  stdio: "inherit",
  shell: windows,
});
process.exit(result.status ?? 1);
