import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

if (process.env.npm_config_global === "true") {
  const cli = fileURLToPath(new URL("./dist/cli.js", import.meta.url));
  const result = spawnSync(process.execPath, [cli, "install-skill"], { stdio: "inherit" });
  if (result.error || result.status !== 0) {
    console.warn("Some Codex skills could not be installed. Run shadow-client install-skill for details.");
  }
}
