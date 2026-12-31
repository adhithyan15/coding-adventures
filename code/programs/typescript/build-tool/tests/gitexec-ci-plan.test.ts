import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { spawnSync } from "node:child_process";
import * as fs from "node:fs";
import * as path from "node:path";
import { Hostile, packageRoot, tsxCli } from "./gitexec-fixtures.js";

describe("CI workflow build planning", () => {
  it("a shared ci.yml edit alone plans every package", () => {
    const h = new Hostile().ciEdit();
    const plan = path.join(h.root, "plan.json");
    const result = spawnSync(process.execPath, [
      tsxCli(), path.join(packageRoot, "src", "index.ts"),
      "--root", h.dir, "--diff-base", "base", "--emit-plan", "--plan-file", plan,
      // Keep the tsx child out of this run's coverage report (see plan.test.ts).
    ], { encoding: "utf-8", env: { ...process.env, NODE_V8_COVERAGE: "" }, timeout: 60_000 });
    expect(result.error).toBeUndefined();
    expect(result.status, result.stderr).toBe(0);
    const emitted = JSON.parse(fs.readFileSync(plan, "utf-8"));
    expect(emitted.force).toBe(true);
    expect(emitted.affected_packages).toBeNull();
  }, 90_000);
});
