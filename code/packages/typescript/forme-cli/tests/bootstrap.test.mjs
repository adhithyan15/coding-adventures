import { mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { afterEach, describe, expect, it } from "vitest";
import {
  bootstrap,
  localInstallOrder,
  npmInvocationForPlatform,
  runCommand,
} from "../bin/bootstrap.mjs";

const roots = [];

afterEach(async () => {
  for (const root of roots.splice(0)) await rm(root, { recursive: true, force: true });
});

async function packageAt(root, name, manifest = {}) {
  const directory = path.join(root, name);
  await mkdir(directory, { recursive: true });
  await writeFile(path.join(directory, "package.json"), JSON.stringify({ name, ...manifest }));
  return directory;
}

describe("local dependency bootstrap", () => {
  it("orders transitive file dependencies leaf-first and deterministically", async () => {
    const root = await mkdtemp(path.join(tmpdir(), "forme-cli-bootstrap-"));
    roots.push(root);
    const leaf = await packageAt(root, "leaf");
    const middle = await packageAt(root, "middle", { dependencies: { leaf: "file:../leaf" } });
    const project = await packageAt(root, "project", {
      dependencies: { middle: "file:../middle" },
      devDependencies: { leaf: "file:../leaf" },
    });

    expect(await localInstallOrder(project)).toEqual([leaf, middle, project]);
  });

  it("reports local dependency cycles before running npm", async () => {
    const root = await mkdtemp(path.join(tmpdir(), "forme-cli-bootstrap-cycle-"));
    roots.push(root);
    const left = await packageAt(root, "left", { dependencies: { right: "file:../right" } });
    await packageAt(root, "right", { dependencies: { left: "file:../left" } });
    await expect(localInstallOrder(left)).rejects.toThrow(/dependency cycle/);
  });

  it("ignores registry dependencies", async () => {
    const root = await mkdtemp(path.join(tmpdir(), "forme-cli-bootstrap-registry-"));
    roots.push(root);
    const project = await packageAt(root, "project", {
      dependencies: { typescript: "^5.0.0" },
    });
    expect(await localInstallOrder(project)).toEqual([project]);
  });

  it("installs the computed order with injectable process and log adapters", async () => {
    const root = await mkdtemp(path.join(tmpdir(), "forme-cli-bootstrap-run-"));
    roots.push(root);
    const leaf = await packageAt(root, "leaf");
    const project = await packageAt(root, "project", {
      dependencies: { leaf: "file:../leaf" },
    });
    const calls = [];
    const logs = [];
    await bootstrap(project, {
      npmCommand: "npm-test",
      log: line => logs.push(line),
      install: async (command, args, cwd) => { calls.push({ command, args, cwd }); },
    });
    expect(calls.map(call => call.cwd)).toEqual([leaf, project]);
    expect(calls.every(call => call.command === "npm-test")).toBe(true);
    expect(calls[0].args).toEqual([
      "install",
      "--silent",
      "--package-lock=false",
      "--legacy-peer-deps",
    ]);
    expect(logs).toEqual(["[bootstrap] leaf", "[bootstrap] project"]);
  });

  it("builds local packages that declare conditional exports even outside frozen mode", async () => {
    const root = await mkdtemp(path.join(tmpdir(), "forme-cli-bootstrap-exports-"));
    roots.push(root);
    const leaf = await packageAt(root, "leaf", {
      exports: { ".": { import: "./dist/index.js" } },
    });
    const project = await packageAt(root, "project", {
      dependencies: { leaf: "file:../leaf" },
    });
    const calls = [];
    await bootstrap(project, {
      npmCommand: "npm-test",
      log: () => {},
      install: async (command, args, cwd) => { calls.push({ command, args, cwd }); },
    });
    expect(calls).toEqual([
      {
        command: "npm-test",
        args: ["install", "--silent", "--package-lock=false", "--legacy-peer-deps"],
        cwd: leaf,
      },
      {
        command: "npm-test",
        args: ["run", "build", "--if-present"],
        cwd: leaf,
      },
      {
        command: "npm-test",
        args: ["install", "--silent", "--package-lock=false", "--legacy-peer-deps"],
        cwd: project,
      },
    ]);
  });

  it("offers a lock-enforced lifecycle-script-free install mode", async () => {
    const root = await mkdtemp(path.join(tmpdir(), "forme-cli-bootstrap-frozen-"));
    roots.push(root);
    const project = await packageAt(root, "project");
    const calls = [];
    await bootstrap(project, {
      frozen: true,
      install: async (command, args, cwd) => { calls.push({ command, args, cwd }); },
    });
    const npm = npmInvocationForPlatform();
    expect(calls).toEqual([
      {
        command: npm.command,
        args: [
          ...npm.argsPrefix,
          "ci",
          "--silent",
          "--ignore-scripts",
          "--legacy-peer-deps",
          "--audit=false",
          "--fund=false",
        ],
        cwd: project,
      },
      {
        command: npm.command,
        args: [...npm.argsPrefix, "run", "build", "--if-present"],
        cwd: project,
      },
    ]);
  });

  it("reports child-process success, exit failure, and spawn failure", async () => {
    const root = await mkdtemp(path.join(tmpdir(), "forme-cli-bootstrap-child-"));
    roots.push(root);
    await expect(runCommand(process.execPath, ["-e", "process.exit(0)"], root)).resolves.toBeUndefined();
    await expect(runCommand(process.execPath, ["-e", "process.exit(7)"], root)).rejects.toThrow(/status 7/);
    await expect(runCommand(path.join(root, "missing-command"), [], root)).rejects.toThrow();
  });

  it("runs Windows npm through the active Node executable without a shell", () => {
    expect(npmInvocationForPlatform("win32", "C:\\tools&more\\nodejs\\node.exe"))
      .toEqual({
        command: "C:\\tools&more\\nodejs\\node.exe",
        argsPrefix: ["C:\\tools&more\\nodejs\\node_modules\\npm\\bin\\npm-cli.js"],
      });
    expect(npmInvocationForPlatform("linux", "/opt/node/bin/node")).toEqual({
      command: "npm",
      argsPrefix: [],
    });
  });
});
