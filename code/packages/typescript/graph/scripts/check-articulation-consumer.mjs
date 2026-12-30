import { execFileSync } from "node:child_process";
import { copyFileSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const graphDir = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const disjointDir = resolve(graphDir, "../disjoint-set");
const fixture = join(graphDir, "tests/consumers/articulation-consumer.ts.txt");
const npm = process.platform === "win32" ? "npm.cmd" : "npm";
const temp = mkdtempSync(join(tmpdir(), "graph-articulation-consumer-"));
const env = {
  ...process.env,
  npm_config_offline: "true",
  npm_config_ignore_scripts: "true",
  npm_config_audit: "false",
  npm_config_fund: "false",
  npm_config_update_notifier: "false",
};
function run(command, args, cwd) {
  return execFileSync(command, args, { cwd, env, encoding: "utf8", stdio: ["ignore", "pipe", "inherit"] });
}
try {
  const disjointTar = run(npm, ["pack", "--silent", "--pack-destination", temp], disjointDir).trim();
  const graphTar = run(npm, ["pack", "--silent", "--pack-destination", temp], graphDir).trim();
  writeFileSync(join(temp, "package.json"), '{"private":true,"type":"module"}\n');
  copyFileSync(fixture, join(temp, "consumer.ts"));
  run(npm, ["install", "--offline", "--ignore-scripts", "--no-audit", "--no-fund", "--no-save", "--package-lock=false",
    join(temp, disjointTar), join(temp, graphTar)], temp);
  run(process.execPath, [join(graphDir, "node_modules/typescript/bin/tsc"), "--module", "NodeNext",
    "--moduleResolution", "NodeNext", "--target", "ES2022", "--strict", "--skipLibCheck",
    "--typeRoots", join(graphDir, "node_modules/@types"), "--types", "node",
    "--outDir", "dist", "consumer.ts"], temp);
  process.stdout.write(run(process.execPath, [join(temp, "dist/consumer.js")], temp));
} finally {
  rmSync(temp, { recursive: true, force: true });
}
