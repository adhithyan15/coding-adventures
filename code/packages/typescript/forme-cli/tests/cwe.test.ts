/**
 * Hostile input at the three places forme-cli touches the host on behalf of
 * someone else: the storage it hands to plugins, the deploy command's files,
 * and the plugin package it installs.  Each test name carries the CWE class it
 * emulates.
 */
import { chmod, link, mkdir, mkdtemp, open, readFile, rm, symlink, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, assertProperty, describe, expect, Gen, it, mutateSequence } from "@coding-adventures/test-bootstrap";
import { createCancellationTokenSource } from "@coding-adventures/forme-stage";
import {
  escapeTerminalText,
  executeDeploy,
  executePluginInstall,
  materializeDeployInput,
  type CapabilityReview,
} from "../src/index.js";
import { createProductCapabilityApis, createProjectStorage } from "../src/capability-apis.js";
import type { HostPorts } from "../src/host-ports.js";

const roots: string[] = [];
const encoder = new TextEncoder();

afterEach(async () => {
  await Promise.all(roots.splice(0).map(root => rm(root, { recursive: true, force: true })));
});

async function temporary(): Promise<string> {
  const root = await mkdtemp(join(tmpdir(), "forme-cli-cwe-"));
  roots.push(root);
  return root;
}

const junction = process.platform === "win32" ? "junction" : "dir";
const offline: HostPorts = {
  readEnv: () => undefined,
  fetch: async () => { throw new Error("the network must not be reached"); },
};

describe("CWE suite: project storage", () => {
  const unsafe = ["", "..", "../x", "a/../../x", "/etc/passwd", "a//b", "./a", "a/.", "a\\..\\b", "a\0b"];

  it("CWE-22: every operation refuses a path that is not a plain relative path", async () => {
    const root = await temporary();
    const storage = createProjectStorage(root);
    for (const path of unsafe) {
      await expect(storage.read(path)).rejects.toThrow(TypeError);
      await expect(storage.write(path, encoder.encode("x"))).rejects.toThrow(TypeError);
      await expect(storage.exists(path)).rejects.toThrow(TypeError);
      await expect(storage.remove(path)).rejects.toThrow(TypeError);
      await expect(storage.stat(path)).rejects.toThrow(TypeError);
      expect(() => storage.watch(path)).toThrow(TypeError);
    }
  });

  it("CWE-22: no generated path with a .. segment is ever written", async () => {
    const root = await temporary();
    const storage = createProjectStorage(join(root, "site"));
    const pieces = ["..", ".", "", "a", "b"];
    const paths: string[] = [];
    assertProperty(Gen.list(1, 5, Gen.integer(0, pieces.length - 1)), indexes => {
      paths.push(indexes.map(index => pieces[Number(index)]).join("/"));
      return true;
    });
    for (const path of paths.filter(value => value.split("/").includes(".."))) {
      await expect(storage.write(path, encoder.encode("x"))).rejects.toThrow(TypeError);
    }
  });

  it("CWE-59: symbolic and hard links cannot be used to read, write or remove outside the root", async () => {
    const root = await temporary();
    const outside = await temporary();
    await writeFile(join(outside, "secret"), "secret");
    await symlink(join(outside, "secret"), join(root, "alias"));
    await symlink(outside, join(root, "linked"), junction);
    await link(join(outside, "secret"), join(root, "hard"));
    const storage = createProjectStorage(root);
    for (const path of ["alias", "linked/secret", "hard"]) {
      await expect(storage.read(path)).rejects.toThrow();
      await expect(storage.write(path, encoder.encode("x"))).rejects.toThrow();
      await expect(storage.remove(path)).rejects.toThrow();
    }
    expect(await storage.stat("alias")).toMatchObject({ type: "symlink" });
    await expect(storage.list("alias")[Symbol.asyncIterator]().next()).rejects.toThrow();
    await expect(createProjectStorage(join(root, "linked")).read("secret")).rejects.toThrow(/real directory/);
    expect(await readFile(join(outside, "secret"), "utf8")).toBe("secret");
  });

  it("CWE-863: a host-reserved tree is invisible to reads, writes, listing and watching", async () => {
    const root = await temporary();
    await mkdir(join(root, "private"));
    await writeFile(join(root, "private", "key"), "k");
    await writeFile(join(root, "public"), "p");
    const storage = createProjectStorage(root, [join(root, "private"), join(root, "not-yet")]);
    for (const path of ["private/key", "private"]) {
      await expect(storage.read(path)).rejects.toThrow(/host-reserved/);
      await expect(storage.write(path, encoder.encode("x"))).rejects.toThrow(/host-reserved/);
      await expect(storage.stat(path)).rejects.toThrow(/host-reserved/);
      await expect(storage.exists(path)).rejects.toThrow(/host-reserved/);
    }
    await expect(storage.write("not-yet/new", encoder.encode("x"))).rejects.toThrow(/host-reserved/);
    expect(() => storage.watch("private")).toThrow(/host-reserved/);
    const listed: string[] = [];
    for await (const entry of storage.list(".")) listed.push(entry.path);
    expect(listed).toEqual(["public"]);
  });

  it("CWE-20: refuses directories as files and non-integer read limits", async () => {
    const root = await temporary();
    await mkdir(join(root, "dir"));
    await writeFile(join(root, "file"), "abc");
    const storage = createProjectStorage(root);
    await expect(storage.read("dir")).rejects.toThrow(/regular file/);
    await expect(storage.write("dir", encoder.encode("x"))).rejects.toThrow(/regular file/);
    await expect(storage.remove("dir")).rejects.toThrow(/regular file/);
    await expect(storage.write("file/child", encoder.encode("x"))).rejects.toThrow();
    await expect(storage.list("file")[Symbol.asyncIterator]().next()).rejects.toThrow(/directory/);
    for (const limit of [-1, 1.5, Number.NaN]) {
      await expect(storage.readBounded("file", limit)).rejects.toThrow(RangeError);
    }
    expect(await storage.exists("missing")).toBe(false);
  });

  it("CWE-22: the absolute filesystem capability refuses relative, NUL, linked and reserved targets", async () => {
    const root = await temporary();
    const reserved = join(root, "private");
    await mkdir(reserved);
    await writeFile(join(root, "file"), "abc");
    await symlink(join(root, "file"), join(root, "alias"));
    const apis = createProductCapabilityApis(root, [reserved], offline).filesystem!;
    for (const path of ["relative", join(root, "a\0b"), join(reserved, "x")]) {
      await expect(apis.readAbsolute(path)).rejects.toThrow();
      await expect(apis.writeAbsolute(path, encoder.encode("x"))).rejects.toThrow();
    }
    for (const path of [join(root, "alias"), reserved, root]) {
      await expect(apis.writeAbsolute(path, encoder.encode("x"))).rejects.toThrow();
    }
    await expect(apis.readAbsolute(root)).rejects.toThrow(/regular file/);
    await apis.writeAbsolute(join(root, "new"), encoder.encode("new"));
    expect(new TextDecoder().decode(await apis.readAbsoluteBounded!(join(root, "new"), 3))).toBe("new");
    await expect(apis.readAbsoluteBounded!(join(root, "new"), 2)).rejects.toThrow(/limit/);
    expect(await apis.homeDir()).not.toBe("");
    expect(await apis.tempDir()).not.toBe("");
  });
});

/** A filesystem deploy whose pieces each test can then corrupt. */
async function deployFixture() {
  const root = await temporary();
  const packaged = await materializeDeployInput({
    site: { variant: { kind: "dist-tree" }, files: { "index.html": encoder.encode("home") } },
  }, "input", root);
  const config = join(root, "fs.json");
  await writeFile(config, JSON.stringify({ root: join(root, "published") }));
  const invocation = {
    cwd: root,
    manifestPath: packaged.manifestPath,
    content: { kind: "directory" as const, path: packaged.contentDirectory },
    target: "fs" as const,
    targetConfigPath: config,
    dryRun: true,
    retryLimit: 0,
  };
  const manifest = JSON.parse(await readFile(packaged.manifestPath, "utf8")) as {
    files: Record<string, { sha256: string }>;
  };
  const digest = manifest.files["index.html"]!.sha256;
  const entry = join(packaged.contentDirectory, `${Buffer.from(digest, "base64").toString("base64url")}.bin`);
  return { root, packaged, config, invocation, digest, entry };
}

describe("CWE suite: deploy command", () => {
  it("CWE-20: refuses malformed, duplicate-keyed and trailing JSON configuration", async () => {
    const { config, invocation } = await deployFixture();
    const hostile = [
      "", "{", "}", "[1", "[1 2]", "{\"a\" 1}", "{a:1}", "{\"a\":1 \"b\":2}", "{\"a\":1,\"a\":2}",
      "{\"a\":\"\n\"}", "\"unterminated", "{} {}", "{\"a\":nope}", "{\"a\":[]}", "[{}]", "[]", "null", "{}",
      "{\"root\":\"\"}", "{\"root\":1}", "{\"root\":\"x\",\"extra\":[1,{\"b\":\"\\\"\"}]}",
    ];
    for (const text of hostile) {
      await writeFile(config, text);
      await expect(executeDeploy(invocation, offline)).rejects.toThrow();
    }
  });

  it("CWE-20: a mutated target config either works or fails cleanly, and never publishes", async () => {
    const { root, config, invocation } = await deployFixture();
    const seed = [...encoder.encode(JSON.stringify({ root: "published" }))];
    const mutants: Uint8Array[] = [];
    assertProperty(Gen.u64(), value => {
      mutants.push(Uint8Array.from(mutateSequence(Uint8Array.from(seed), value, 6)));
      return true;
    });
    for (const mutant of mutants.slice(0, 40)) {
      await writeFile(config, mutant);
      try { await executeDeploy(invocation, offline); }
      catch (error) { expect(error).toBeInstanceOf(Error); }
    }
    await expect(readFile(join(root, "published", "index.html"))).rejects.toThrow();
  });

  it("CWE-400: refuses retry counts and input files beyond their bounds", async () => {
    const { config, invocation } = await deployFixture();
    for (const retryLimit of [-1, 11, 1.5, Number.NaN]) {
      await expect(executeDeploy({ ...invocation, retryLimit }, offline)).rejects.toThrow(/--retry/);
    }
    const huge = await open(config, "w");
    await huge.truncate(32 * 1024 * 1024);
    await huge.close();
    await expect(executeDeploy(invocation, offline)).rejects.toThrow(/bounded/);
  });

  it("CWE-59: refuses linked or non-regular inputs and content", async () => {
    const { root, packaged, invocation, entry } = await deployFixture();
    const alias = join(root, "alias.json");
    await symlink(packaged.manifestPath, alias);
    await expect(executeDeploy({ ...invocation, manifestPath: alias }, offline)).rejects.toThrow(/unlinked/);
    await expect(executeDeploy({ ...invocation, manifestPath: root }, offline)).rejects.toThrow(/unlinked/);
    const linkedContent = join(root, "content-alias");
    await symlink(packaged.contentDirectory, linkedContent, junction);
    await expect(executeDeploy({ ...invocation, content: { kind: "directory", path: linkedContent } }, offline))
      .rejects.toThrow(/real directory/);
    await link(entry, join(root, "second-name"));
    await expect(executeDeploy({ ...invocation, dryRun: false }, offline)).rejects.toThrow(/unlinked/);
    await rm(entry);
    await symlink(join(root, "second-name"), entry);
    await expect(executeDeploy({ ...invocation, dryRun: false }, offline)).rejects.toThrow(/unlinked/);
  });

  it("CWE-354: refuses content that is missing or no longer the manifest's size", async () => {
    const { invocation, entry } = await deployFixture();
    await writeFile(entry, "longer than before");
    await expect(executeDeploy({ ...invocation, dryRun: false }, offline)).rejects.toThrow();
    await rm(entry);
    await expect(executeDeploy(invocation, offline)).rejects.toThrow(/exactly match/);
  });

  it("CWE-20: refuses hostile inline content descriptors and bodies", async () => {
    const { root, invocation, digest } = await deployFixture();
    for (const fd of [0, 2, 1025, 3.5]) {
      await expect(executeDeploy({ ...invocation, content: { kind: "inline", fd } }, offline))
        .rejects.toThrow(/--content-inline-fd/);
    }
    const bodies = [
      "[]", "null", "{}", "{\"other\":\"\"}", JSON.stringify({ [digest]: 1 }),
      JSON.stringify({ [digest]: "***" }), JSON.stringify({ [digest]: "aG9tZR==" }),
    ];
    const path = join(root, "inline.json");
    for (const body of bodies) {
      await writeFile(path, body);
      const handle = await open(path, "r");
      try {
        await expect(executeDeploy({ ...invocation, content: { kind: "inline", fd: handle.fd } }, offline))
          .rejects.toThrow(TypeError);
      } finally {
        await handle.close();
      }
    }
    await writeFile(path, JSON.stringify({ [digest]: Buffer.from("home").toString("base64") }));
    const aborted = await open(path, "r");
    try {
      const controller = new AbortController();
      controller.abort();
      await expect(executeDeploy({
        ...invocation, content: { kind: "inline", fd: aborted.fd }, signal: controller.signal,
      }, offline)).rejects.toThrow(/abort/);
    } finally {
      await aborted.close();
    }
    const directory = await open(root, "r");
    try {
      await expect(executeDeploy({ ...invocation, content: { kind: "inline", fd: directory.fd } }, offline))
        .rejects.toThrow(/regular file/);
    } finally {
      await directory.close();
    }
  });

  it("CWE-522: a GitHub config cannot redirect the token to another variable or target", async () => {
    const { root, config, invocation } = await deployFixture();
    const asked: string[] = [];
    const host: HostPorts = { ...offline, readEnv: name => { asked.push(name); return "token"; } };
    const good = {
      owner: "o", repository: "r", ref: "refs/heads/gh-pages", deploymentOwner: "d", destination: "site",
      tokenEnv: "GITHUB_TOKEN",
    };
    const github = { ...invocation, target: "github-pages" as const, dryRun: false };
    for (const bad of [{ ...good, tokenEnv: "AWS_SECRET_ACCESS_KEY" }, { ...good, owner: 1 }, { ...good, extra: 1 }]) {
      await writeFile(config, JSON.stringify(bad));
      await expect(executeDeploy(github, host)).rejects.toThrow(TypeError);
    }
    expect(asked).toEqual([]);
    await writeFile(config, JSON.stringify(good));
    const bootstrap = join(root, "bootstrap.json");
    await writeFile(bootstrap, JSON.stringify({ ...good, owner: "someone-else" }));
    for (const dryRun of [true, false]) {
      await expect(executeDeploy({ ...github, dryRun, bootstrapOwnershipPath: bootstrap }, host))
        .rejects.toThrow(/does not match/);
    }
    await writeFile(config, JSON.stringify({ root: join(root, "published") }));
    await expect(executeDeploy({ ...invocation, bootstrapOwnershipPath: bootstrap }, offline))
      .rejects.toThrow(/supported only for github-pages/);
  });

  it("CWE-20: refuses to package outputs that are absent or are not bytes", async () => {
    const root = await temporary();
    await expect(materializeDeployInput({ a: null, b: "text", c: { variant: { kind: "other" } } }, "input", root))
      .rejects.toThrow(/at least one/);
    await expect(materializeDeployInput({
      site: { variant: { kind: "dist-tree" }, files: { "index.html": "home" } },
    }, "input", root)).rejects.toThrow(/not bytes/);
    await expect(materializeDeployInput({}, ".", root)).rejects.toThrow(/child/);
    await writeFile(join(root, "plain"), "x");
    await expect(materializeDeployInput({
      site: { variant: { kind: "dist-tree" }, files: { "index.html": encoder.encode("home") } },
    }, "plain/input", root)).rejects.toThrow();
  });
});

const INSTALL_MANIFEST = `
manifestVersion = 1
[plugin]
name = "@example/hostile-install"
version = "1.0.0"
apiVersion = 2
[runtime]
kind = "node"
entry = "plugin.mjs"
[[capabilities.required]]
realm = "storage"
scope = "read"
reason = "\\u001b[2J read content"
[[capabilities.optional]]
realm = "network"
scope = "*"
reason = "Fetch"
[[contributes.stages]]
id = "hostile-install"
consumes = "ContentSource"
produces = "ContentNode"
`;

async function installFixture() {
  const root = await temporary();
  const projectRoot = join(root, "project");
  const packagePath = join(root, "package");
  await mkdir(projectRoot, { mode: 0o700 });
  await mkdir(packagePath, { mode: 0o700 });
  await writeFile(join(packagePath, "plugin.toml"), INSTALL_MANIFEST);
  await writeFile(join(packagePath, "plugin.mjs"), "export const plugin = true;\n");
  const invocation = {
    projectRoot,
    packagePath,
    storageRoot: projectRoot,
    cacheDir: null,
    trustStorePath: join(root, "missing-trust.toml"),
    reviewCapability: async (_review: CapabilityReview) => true,
  };
  return { root, projectRoot, packagePath, invocation };
}

describe("CWE suite: plugin install", () => {
  it("CWE-59: refuses links, grants.toml and a package without a manifest", async () => {
    const { root, packagePath, invocation } = await installFixture();
    await symlink(join(root, "package"), join(root, "alias"), junction);
    await expect(executePluginInstall({ ...invocation, packagePath: join(root, "alias") }))
      .rejects.toThrow(/real directory/);
    await expect(executePluginInstall({ ...invocation, packagePath: "" })).rejects.toThrow(/must be a path/);
    await symlink("/etc/passwd", join(packagePath, "leak"));
    await expect(executePluginInstall(invocation)).rejects.toThrow(/symbolic link/);
    await rm(join(packagePath, "leak"));
    await link(join(packagePath, "plugin.mjs"), join(packagePath, "twin.mjs"));
    await expect(executePluginInstall(invocation)).rejects.toThrow(/singly-linked/);
    await rm(join(packagePath, "twin.mjs"));
    await writeFile(join(packagePath, "Grants.toml"), "forged");
    await expect(executePluginInstall(invocation)).rejects.toThrow(/grants\.toml/);
    await rm(join(packagePath, "Grants.toml"));
    await rm(join(packagePath, "plugin.toml"));
    await expect(executePluginInstall(invocation)).rejects.toThrow(/plugin\.toml/);
  });

  it("CWE-400/674: refuses a package that is too deep or holds an oversized file", async () => {
    const { packagePath, invocation } = await installFixture();
    const sparse = await open(join(packagePath, "big.bin"), "w");
    await sparse.truncate(64 * 1024 * 1024);
    await sparse.close();
    await expect(executePluginInstall(invocation)).rejects.toThrow(/per-file byte limit/);
    await rm(join(packagePath, "big.bin"));
    await mkdir(join(packagePath, ...Array.from({ length: 258 }, () => "d")), { recursive: true });
    await expect(executePluginInstall(invocation)).rejects.toThrow(/limit/);
  });

  it("CWE-269: a denied or failing review and a shared project root install nothing", async () => {
    const { projectRoot, invocation } = await installFixture();
    await expect(executePluginInstall({ ...invocation, reviewCapability: async () => false }))
      .rejects.toThrow(/was denied/);
    await expect(executePluginInstall({
      ...invocation, reviewCapability: async () => { throw new Error("reviewer crashed"); },
    })).rejects.toThrow("reviewer crashed");
    const cancelled = createCancellationTokenSource();
    cancelled.cancel("stop");
    await expect(executePluginInstall({ ...invocation, cancellation: cancelled.token })).rejects.toThrow();
    if (process.platform !== "win32") {
      await chmod(projectRoot, 0o777);
      await expect(executePluginInstall(invocation)).rejects.toThrow(/not writable by group or others/);
    }
    await expect(readFile(join(projectRoot, "forme-plugins"))).rejects.toThrow(/ENOENT/);
  });

  it("CWE-269: a refused optional capability is left out of the grants", async () => {
    const { invocation } = await installFixture();
    const result = await executePluginInstall({
      ...invocation,
      now: () => new Date("2020-01-02T00:00:00Z"),
      reviewCapability: async review => review.required,
    });
    const grants = await readFile(join(result.destinationPath, "grants.toml"), "utf8");
    expect(grants).toContain("storage:read");
    expect(grants.includes("network")).toBe(false);
  });

  it("CWE-150: no control or bidirectional character survives into the terminal", () => {
    assertProperty(Gen.list(0, 30, Gen.integer(0, 0x2100)), codes => {
      const escaped = escapeTerminalText(String.fromCodePoint(...codes.map(Number)));
      return !/[\u0000-\u001f\u007f-\u009f\u061c\u200e\u200f\u2028-\u202e\u2066-\u2069]/.test(escaped);
    });
  });
});
