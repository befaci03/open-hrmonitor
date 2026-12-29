// Updates the database and the Worker, with the settings from wrangler.local.jsonc if you have one.
import { existsSync } from "node:fs";
import { join } from "node:path";

const config = existsSync(join(import.meta.dir, "wrangler.local.jsonc")) ? "wrangler.local.jsonc" : "wrangler.jsonc";
console.log(`Settings: ${config}`);

for (const args of [["d1", "migrations", "apply", "gallery", "--remote"], ["deploy", ...process.argv.slice(2)]]) {
  const { exitCode } = Bun.spawnSync(["bunx", "wrangler", ...args, "--config", config], {
    cwd: import.meta.dir,
    stdio: ["inherit", "inherit", "inherit"],
  });
  if (exitCode !== 0) process.exit(exitCode);
}
