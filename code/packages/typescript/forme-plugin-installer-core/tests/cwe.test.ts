/**
 * The installer takes a plugin package from someone else and writes it to
 * disk.  Each test emulates one CWE class with a hostile package or a hostile
 * filesystem and shows the installer refuses it without writing outside the
 * install root.
 */
import { mkdtemp, mkdir, readdir, realpath, rm, symlink, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, assertProperty, describe, expect, Gen, it } from "@coding-adventures/test-bootstrap";
import { PLUGIN_INSTALL_LIMITS, installPreparedPlugin, preparePluginInstallSnapshot } from "../src/index.js";

const roots: string[] = [];
afterEach(async () => {
  await Promise.all(roots.splice(0).map(root => rm(root, { recursive: true, force: true })));
});

const bytes = (text: string) => new TextEncoder().encode(text);
const MANIFEST = `
manifestVersion = 1
[plugin]
name = "@example/hostile"
version = "1.0.0"
apiVersion = 2
[runtime]
kind = "node"
entry = "plugin.mjs"
[[capabilities.required]]
realm = "storage"
scope = "read"
reason = "read"
[[contributes.stages]]
id = "s"
consumes = "ContentSource"
produces = "ContentNode"
`;

function options(installRoot: string, extraPath?: string) {
  return {
    installRoot,
    files: [
      { path: "plugin.toml", bytes: bytes(MANIFEST) },
      { path: "plugin.mjs", bytes: bytes("export {};\n") },
      ...(extraPath === undefined ? [] : [{ path: extraPath, bytes: bytes("x") }]),
    ],
    trustStore: { trustedKeys: [] },
    reviewedGrants: [{ capability: "storage:read", grantedAt: "2026-09-30T13:30:00Z" }],
    capabilityEnvironment: { storageRoot: "/tmp/content", cacheDir: null },
  };
}

async function temporary(): Promise<string> {
  const root = await realpath(await mkdtemp(join(tmpdir(), "forme-installer-cwe-")));
  roots.push(root);
  return root;
}

const verifyWindowsAcl = async () => true;

describe("CWE suite: plugin installer", () => {
  it("CWE-22: refuses traversal, absolute, drive and backslash paths", () => {
    for (const path of ["../x", "a/../../x", "/etc/passwd", "\\\\server\\share", "C:/x", "a\\..\\x", "..", "a/..", "x\0y"]) {
      expect(() => preparePluginInstallSnapshot(options("/tmp/plugins", path))).toThrow(TypeError);
    }
  });

  it("CWE-22: no generated path containing a dot-dot segment is ever accepted", () => {
    const segment = Gen.oneOf(...["..", ".", "a", "b", "", "%2e%2e", "．．", "…"].map(value =>
      Gen.integer(0, 0).map(() => value)));
    assertProperty(Gen.list(1, 5, segment), parts => {
      if (!parts.includes("..")) return true;
      try {
        preparePluginInstallSnapshot(options("/tmp/plugins", parts.join("/")));
        return false;
      } catch (error) {
        return error instanceof TypeError;
      }
    });
  });

  it("CWE-20: refuses an unreviewed required capability and an undeclared grant", () => {
    expect(() => preparePluginInstallSnapshot({ ...options("/tmp/plugins"), reviewedGrants: [] }))
      .toThrow(/was not granted/);
    expect(() => preparePluginInstallSnapshot({
      ...options("/tmp/plugins"),
      reviewedGrants: [{ capability: "network:*", grantedAt: "2026-09-30T13:30:00Z" }],
    })).toThrow(/not declared/);
  });

  it("CWE-770: refuses more files than the limit before reading any of them", () => {
    const base = options("/tmp/plugins");
    const files = Array.from({ length: PLUGIN_INSTALL_LIMITS.maxFileCount + 1 }, () => base.files[0]!);
    expect(() => preparePluginInstallSnapshot({ ...base, files })).toThrow(/file limit/);
  });

  it("CWE-59: refuses a symlinked install root and a symlinked existing target", async () => {
    const parent = await temporary();
    const real = join(parent, "real");
    const outside = join(parent, "outside");
    await mkdir(real);
    await mkdir(outside);
    const link = join(parent, "link");
    const kind = process.platform === "win32" ? "junction" : "dir";
    await symlink(real, link, kind);
    await expect(installPreparedPlugin({
      prepared: preparePluginInstallSnapshot(options(link)), verifyWindowsAcl,
    })).rejects.toMatchObject({ code: "ROOT_UNSAFE" });

    const prepared = preparePluginInstallSnapshot(options(real));
    await symlink(outside, prepared.destinationPath, kind);
    await expect(installPreparedPlugin({ prepared, verifyWindowsAcl }))
      .rejects.toMatchObject({ code: "TARGET_UNSAFE" });
    expect(await readdir(outside)).toEqual([]);
  });

  it("CWE-362: a second installer cannot enter while the lock is held", async () => {
    const root = await temporary();
    const prepared = preparePluginInstallSnapshot(options(root));
    await mkdir(join(root, `.${prepared.destinationName}.forme-lock`));
    await expect(installPreparedPlugin({ prepared, verifyWindowsAcl }))
      .rejects.toMatchObject({ code: "TARGET_BUSY" });
  });

  it("CWE-703: a cancelled install publishes nothing and leaves no lock", async () => {
    const root = await temporary();
    const prepared = preparePluginInstallSnapshot(options(root));
    await expect(installPreparedPlugin({ prepared, verifyWindowsAcl, signal: AbortSignal.abort() }))
      .rejects.toMatchObject({ code: "ABORTED" });
    expect(await readdir(root)).toEqual([]);
  });

  it("CWE-703: an install root that is missing or is a file is refused", async () => {
    const root = await temporary();
    await writeFile(join(root, "file"), "not a directory");
    for (const installRoot of [join(root, "missing"), join(root, "file")]) {
      await expect(installPreparedPlugin({
        prepared: preparePluginInstallSnapshot(options(installRoot)), verifyWindowsAcl,
      })).rejects.toMatchObject({ code: "ROOT_UNSAFE" });
    }
  });
});
