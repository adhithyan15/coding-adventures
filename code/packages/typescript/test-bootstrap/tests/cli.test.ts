import { describe, it } from "node:test";
import * as fs from "node:fs";
import { tmpdir } from "node:os";
import * as path from "node:path";
import process from "node:process";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { expect } from "../dist/matchers.js";
import { testBootstrapCliSpec } from "../dist/cli_spec.js";
import { USAGE_EXIT } from "../dist/harness.js";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const CLI_PATH = path.resolve(__dirname, "../bin/cli.mjs");

function runCli(...args: string[]) {
  const result = spawnSync(process.execPath, [CLI_PATH, ...args], {
    encoding: "utf-8",
  });
  return {
    status: result.status,
    stdout: result.stdout ?? "",
    stderr: result.stderr ?? "",
  };
}

describe("CLI Builder integration for test-bootstrap (TF01b)", () => {
  it("exports a valid declarative CliSpec", () => {
    expect(testBootstrapCliSpec.name).toBe("test-bootstrap");
    expect(testBootstrapCliSpec.specVersion).toBe("1.0");
    expect(testBootstrapCliSpec.version).toBe("0.2.0");
    expect(testBootstrapCliSpec.parsingMode).toBe("gnu");
    expect(testBootstrapCliSpec.builtinFlags.help).toBe(true);
    expect(testBootstrapCliSpec.builtinFlags.version).toBe(true);

    const flagIds = testBootstrapCliSpec.flags.map((f) => f.id);
    expect(flagIds).toContain("seed");
    expect(flagIds).toContain("sabotage");
    expect(flagIds).toContain("reporter");
    expect(flagIds).toContain("filter");
    expect(flagIds).toContain("bail");
    expect(flagIds).toContain("timeout");
    expect(flagIds).toContain("self-corpus");
  });

  it("--help prints usage information and exits with code 0", () => {
    const res = runCli("--help");
    expect(res.status).toBe(0);
    expect(res.stdout).toContain("USAGE");
    expect(res.stdout).toContain("test-bootstrap [OPTIONS] [FILES...]");
    expect(res.stdout).toContain("--seed");
    expect(res.stdout).toContain("--sabotage");
    expect(res.stdout).toContain("--reporter");
    expect(res.stdout).toContain("-h, --help");
  });

  it("--version prints package version and exits with code 0", () => {
    const res = runCli("--version");
    expect(res.status).toBe(0);
    const manifest = JSON.parse(fs.readFileSync(new URL("../package.json", import.meta.url), "utf-8"));
    expect(res.stdout.trim()).toBe(manifest.version);
  });

  it("unknown flag exits with USAGE_EXIT (code 2)", () => {
    const res = runCli("--unrecognized-option");
    expect(res.status).toBe(USAGE_EXIT);
    expect(res.stderr).toContain("usage error");
  });

  it("invalid enum value exits with USAGE_EXIT (code 2)", () => {
    const res = runCli("--sabotage", "invalid-mode");
    expect(res.status).toBe(USAGE_EXIT);
    expect(res.stderr).toContain("usage error");
  });

  it("nonexistent test file exits with code 1", () => {
    const res = runCli("nonexistent-test-file.test.ts");
    expect(res.status).toBe(1);
    expect(res.stderr).toContain("test file not found");
  });

  it("executing valid test files passes with exit code 0", () => {
    const matchersTest = path.resolve(__dirname, "matchers.test.ts");
    const res = runCli(matchersTest);
    expect(res.status).toBe(0);
    expect(res.stdout).toContain("Level 1 matchers");
    expect(res.stdout).toContain("pass");
  });

  it("the self-corpus refuses every sabotage mode but always-pass", () => {
    for (const mode of ["never-pass", "invert", "timeout", "crash"]) {
      const res = runCli("--sabotage", mode);
      expect(res.status).toBe(USAGE_EXIT);
      expect(res.stdout).toBe("");
      expect(res.stderr).toContain("the self-corpus accepts only --sabotage always-pass");
    }
  });

  it("sabotage always-pass mode exits with code 1 and emits not ok TAP line", () => {
    const res = runCli("--sabotage", "always-pass");
    expect(res.status).toBe(1);
    expect(res.stdout).toContain("not ok");
  });

  it("runs the staged self-corpus from an installed package layout", () => {
    const installed = fs.mkdtempSync(path.join(tmpdir(), "test-bootstrap-installed-"));
    try {
      for (const entry of ["dist", "package.json"]) {
        fs.cpSync(path.join(__dirname, "..", entry), path.join(installed, entry), { recursive: true });
      }
      const env = { ...process.env };
      delete env.TF_CORPUS;
      delete env.NODE_TEST_CONTEXT;
      const manifest = JSON.parse(fs.readFileSync(path.join(installed, "package.json"), "utf-8"));
      const entry = manifest.bin["test-bootstrap"];
      expect(entry).toBe("./dist/cli.mjs");
      const result = spawnSync(process.execPath, [path.join(installed, entry), "--self-corpus"], {
        cwd: installed, env, encoding: "utf-8",
      });
      expect(result.status).toBe(0);
      expect(result.stdout).toContain("1..85");

      const staged = path.join(installed, "dist", "fixtures", "test-bootstrap-v1", "cases.json");
      const override = path.join(installed, "override.tfv");
      const tfv = JSON.parse(fs.readFileSync(staged, "utf-8"));
      fs.writeFileSync(override, tfv);
      const invalidUtf8 = Buffer.from(JSON.stringify(tfv + "# malformed-utf8-placeholder\n"));
      const marker = invalidUtf8.indexOf("malformed-utf8-placeholder");
      expect(marker > 0).toBe(true);
      invalidUtf8[marker] = 0xff;
      for (const corrupt of [
        invalidUtf8, JSON.stringify(tfv + "# \uD800\n"), '{"case":"hidden"}', "not-json", '"not-tfv"',
      ]) {
        fs.writeFileSync(staged, corrupt);
        const refused = spawnSync(process.execPath, [path.join(installed, entry), "--self-corpus"], {
          cwd: installed, env, encoding: "utf-8",
        });
        expect(refused.status).toBe(1);
        expect(refused.stdout).toBe("");
        expect(refused.stderr).toBe("invalid staged test-bootstrap corpus\n");
      }
      const rawCorpus = spawnSync(process.execPath, [path.join(installed, entry), "--self-corpus"], {
        cwd: installed, env: { ...env, TF_CORPUS: override }, encoding: "utf-8",
      });
      expect(rawCorpus.status).toBe(0);
      expect(rawCorpus.stdout).toBe(result.stdout);
    } finally {
      fs.rmSync(installed, { recursive: true, force: true });
    }
  });

  it("default invocation runs self-corpus and exits with code 0", () => {
    const res = runCli();
    expect(res.status).toBe(0);
    expect(res.stdout).toContain("TAP version 14");
    expect(res.stdout).toContain("1..85");
  });
});
