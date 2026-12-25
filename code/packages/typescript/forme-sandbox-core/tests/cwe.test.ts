/**
 * The sandbox core stages someone else's code and then starts a native helper
 * for it.  Each test emulates one CWE class at that boundary.
 */
import { mkdtemp, readdir, rm, symlink, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { afterEach, assertProperty, describe, expect, Gen, it } from "@coding-adventures/test-bootstrap";
import { computeManifestHash, type Manifest } from "@coding-adventures/forme-manifest";
import {
  launchWithNativeHelper,
  stageVerifiedPlugin,
  type NativeSandboxPolicy,
  type SandboxLaunchRequest,
} from "../src/index.js";

const roots: string[] = [];
afterEach(async () => {
  await Promise.all(roots.splice(0).map(root => rm(root, { recursive: true, force: true })));
});

const helper = fileURLToPath(new URL("./fixtures/readiness-helper.mjs", import.meta.url));
const SCHEMA = new TextEncoder().encode('{"type":"object"}\n');
const SCHEMA_HASH = "sha256:9091a8164f97eaca182b3d06d0e5a59e923c880ebc0148056c453c651f5b46cb";

async function temporary(): Promise<string> {
  const root = await mkdtemp(join(tmpdir(), "forme-sandbox-cwe-"));
  roots.push(root);
  return root;
}

async function request(overrides: Partial<SandboxLaunchRequest> = {}): Promise<SandboxLaunchRequest> {
  const manifest: Manifest = {
    manifestVersion: 1,
    plugin: { name: "@example/hostile", version: "1.0.0", apiVersion: 2 },
    runtime: { kind: "node", entry: "entry.mjs" },
    capabilities: { required: [], optional: [] },
    contributes: { stages: [{ id: "main", consumes: "ContentSource", produces: "ContentNode" }], kinds: [] },
    resources: { maxMemoryMb: 64, maxWallClockMs: 1_000, maxFileDescriptors: 32 },
  };
  const entryBytes = new TextEncoder().encode("process.stdin.resume();\n");
  return {
    plugin: { manifest, manifestHash: computeManifestHash(manifest, entryBytes), entryBytes },
    stage: manifest.contributes.stages[0]!,
    instanceId: "hostile/main",
    workingDirectory: await temporary(),
    resources: manifest.resources,
    configSchema: null,
    ...overrides,
  };
}

const schema = (relativePath: string, hash = SCHEMA_HASH) => ({ relativePath, bytes: SCHEMA, hash });

describe("CWE suite: sandbox core", () => {
  it("CWE-22: refuses schema paths that are absolute, empty, NUL-bearing or climb out", async () => {
    for (const path of ["", "..", "../x.json", "a/../../x.json", "/etc/passwd", "a\0.json"]) {
      await expect(stageVerifiedPlugin(await request({ configSchema: schema(path) })))
        .rejects.toMatchObject({ code: "INVALID_LAUNCH_REQUEST" });
    }
  });

  it("CWE-22: any path that starts with .. is refused, whatever follows", async () => {
    const base = await request();
    const tails: string[] = [];
    assertProperty(Gen.list(1, 6, Gen.integer(32, 126)), codes => {
      tails.push(String.fromCharCode(...codes.map(Number)));
      return true;
    });
    for (const tail of tails.slice(0, 25)) {
      await expect(stageVerifiedPlugin({
        ...base, workingDirectory: await temporary(), configSchema: schema(`../${tail}`),
      })).rejects.toMatchObject({ code: "INVALID_LAUNCH_REQUEST" });
    }
  });

  it("CWE-59: refuses a working directory that is a symlink, a file, missing or occupied", async () => {
    const parent = await temporary();
    const target = await temporary();
    const link = join(parent, "link");
    await symlink(target, link, process.platform === "win32" ? "junction" : "dir");
    await writeFile(join(parent, "file"), "x");
    for (const workingDirectory of [link, join(parent, "file"), join(parent, "missing"), parent]) {
      await expect(stageVerifiedPlugin(await request({ workingDirectory })))
        .rejects.toMatchObject({ code: "INVALID_LAUNCH_REQUEST" });
    }
    expect(await readdir(target)).toEqual([]);
  });

  it("CWE-345: refuses a schema whose bytes do not match the verified hash", async () => {
    await expect(stageVerifiedPlugin(await request({
      configSchema: schema("schema.json", `sha256:${"0".repeat(64)}`),
    }))).rejects.toMatchObject({ code: "SNAPSHOT_IDENTITY_MISMATCH" });
  });

  it("CWE-20: refuses an undeclared or altered stage and a NUL instance id", async () => {
    const base = await request();
    for (const overrides of [
      { stage: { ...base.stage, id: "other" } },
      { stage: { ...base.stage, produces: "Elsewhere" } },
      { instanceId: "" },
      { instanceId: "a\0b" },
    ]) {
      await expect(stageVerifiedPlugin(await request(overrides as Partial<SandboxLaunchRequest>)))
        .rejects.toMatchObject({ code: "INVALID_LAUNCH_REQUEST" });
    }
  });

  it("CWE-78: shell metacharacters stay one literal argument and are never executed", async () => {
    const value = await request({ instanceId: "x; touch pwned $(touch pwned2) `touch pwned3` | cat" });
    const policy: NativeSandboxPolicy = {
      platform: process.platform,
      provider: "forme-test-v1",
      launcherExecutable: process.execPath,
      launcherPrefixArguments: [helper],
      ...(process.platform === "win32" ? { supervisorControl: "windows-fd4" as const } : {}),
    };
    const child = await launchWithNativeHelper(value, policy, { readinessTimeoutMs: 5_000 });
    child.signal("SIGKILL");
    await child.exited;
    expect((await readdir(value.workingDirectory)).filter(name => name.startsWith("pwned"))).toEqual([]);
  });
});
