// Git test suites share these fixtures and keep a separate file budget for each group.

import { expect, it } from "@coding-adventures/test-bootstrap";
import { execFileSync, spawnSync, type SpawnSyncReturns } from "node:child_process";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import { fileURLToPath } from "node:url";
import { gitEnv, resolveGit } from "../src/gitexec.js";
import {
  CI_WORKFLOW_PATH as CI,
  analyzeCIWorkflowChanges,
  getFileDiff,
  unreadableCIWorkflowChange,
} from "../src/ci-workflow.js";

export const packageRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
// Git's reasons for refusing a lazy fetch: the first from GIT_NO_LAZY_FETCH
// (gits 2.44 to 2.55 print it), the second from the empty GIT_ALLOW_PROTOCOL.
// Newer gits refuse under GIT_NO_LAZY_FETCH without a word and report only
// the missing object, so a test proving *why* git failed also accepts stderr
// naming the object it dropped (failedOnMissing).
const FETCH_REFUSED = ["lazy fetching disabled", "not allowed"];

/** Whether git failed on the dropped object: a stated refusal, or its id. */
export function failedOnMissing(stderr: string, dropped: string): boolean {
  return FETCH_REFUSED.some((reason) => stderr.includes(reason)) || stderr.includes(dropped);
}
const PROXY_VARIABLES = ["HTTPS_PROXY", "https_proxy", "HTTP_PROXY", "http_proxy", "ALL_PROXY", "all_proxy"];
export const posixOnly = process.platform === "win32" ? it.skip : it;

// -- Hostile repository fixture ----------------------------------------------

/**
 * A two-commit repository, a trap script that leaves a marker, and an
 * environment that ignores the runner's own git configuration.
 */
export class Hostile {
  readonly root: string;
  readonly dir: string;
  readonly marker: string;
  readonly trap: string;
  readonly env: NodeJS.ProcessEnv;

  constructor() {
    this.root = tempDir();
    this.dir = path.join(this.root, "repo");
    this.marker = path.join(this.root, "trap-fired");
    this.trap = path.join(this.root, "trap.sh");
    this.env = { ...process.env, GIT_CONFIG_NOSYSTEM: "1", GIT_CONFIG_GLOBAL: "/dev/null" };
    for (const key of PROXY_VARIABLES) delete this.env[key];
    fs.writeFileSync(this.trap, `#!/bin/sh\ntouch '${this.marker}'\ncat "$1" 2>/dev/null\nexit 0\n`, { mode: 0o755 });
    fs.mkdirSync(this.dir);
    this.git("init", "-q", "-b", "main");
    this.write("code/packages/typescript/demo/BUILD", "npm test\n");
    this.write("code/packages/typescript/demo/ci.txt", "one\n");
    this.git("add", "-A");
    this.git("commit", "-qm", "base");
    this.git("branch", "base");
    this.write("code/packages/typescript/demo/BUILD", "npm test\nnpm run lint\n");
    this.write("code/packages/typescript/demo/ci.txt", "two\n");
    this.git("add", "-A");
    this.git("commit", "-qm", "change");
  }

  git(...args: string[]): string {
    return this.gitIn(this.dir, ...args);
  }

  gitIn(cwd: string, ...args: string[]): string {
    return execFileSync("git", [
      "-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false", ...args,
    ], { cwd, env: this.env, encoding: "utf-8", stdio: ["ignore", "pipe", "pipe"] }).trim();
  }

  /** The negative control: an unhardened git. */
  plain(args: string[], extraEnv: NodeJS.ProcessEnv = {}): { out: string; ok: boolean } {
    const result = spawnSync("git", args, {
      cwd: this.dir, env: { ...this.env, ...extraEnv }, encoding: "utf-8", timeout: 30_000,
    });
    return { out: result.stdout ?? "", ok: result.status === 0 };
  }

  write(rel: string, body: string): void {
    const file = path.join(this.dir, rel);
    fs.mkdirSync(path.dirname(file), { recursive: true });
    fs.writeFileSync(file, body);
  }

  tripped(): boolean {
    if (!fs.existsSync(this.marker)) return false;
    fs.unlinkSync(this.marker);
    return true;
  }

  dropObject(oid: string): void {
    fs.unlinkSync(path.join(this.dir, ".git", "objects", oid.slice(0, 2), oid.slice(2)));
  }

  claimPartialClone(url: string): void {
    this.git("config", "core.repositoryformatversion", "1");
    this.git("config", "extensions.partialClone", "origin");
    this.git("config", "remote.origin.promisor", "true");
    this.git("config", "remote.origin.url", url);
  }

  /** Make ci.yml's last commit a shared (non-toolchain) edit. */
  ciEdit(): this {
    this.write(CI, "jobs:\n  build:\n    runs-on: ubuntu-latest\n");
    this.git("add", "-A");
    this.git("commit", "-qm", "ci");
    this.git("branch", "-f", "base");
    this.write(CI, "jobs:\n  build:\n    runs-on: ubuntu-24.04\n");
    this.git("add", "-A");
    this.git("commit", "-qm", "ci change");
    return this;
  }
}

export function tempDir(): string {
  return fs.mkdtempSync(path.join(os.tmpdir(), "gitexec-test-"));
}

export function plainSync(dir: string, ...args: string[]): void {
  execFileSync("git", args, {
    cwd: dir,
    env: { ...process.env, GIT_CONFIG_NOSYSTEM: "1", GIT_CONFIG_GLOBAL: "/dev/null" },
    stdio: "ignore",
  });
}

export function restore(key: string, value: string | undefined): void {
  if (value === undefined) delete process.env[key];
  else process.env[key] = value;
}

/**
 * Run `body` with `vars` set in this process's environment (undefined
 * removes one), then put every one back. The redirect tests set what a
 * hostile caller would, and must not leak it into the next test.
 */
export function withEnv<T>(vars: Record<string, string | undefined>, body: () => T): T {
  const saved = Object.keys(vars).map((key) => [key, process.env[key]] as const);
  for (const [key, value] of Object.entries(vars)) restore(key, value);
  try {
    return body();
  } finally {
    for (const [key, value] of saved) restore(key, value);
  }
}

/** gitEnv(root), which these tests expect to exist. */
export function builtEnv(root: string): Record<string, string> {
  const env = gitEnv(root);
  if (env === undefined) throw new Error(`no git environment for ${root}`);
  return env;
}

/**
 * Start git exactly as capture() does (the git resolveGit trusts, the
 * environment gitEnv builds, standard input closed) but with `args` given
 * whole, plus `extraEnv`. The layer tests drop one piece of the hardening
 * at a time to show each piece holds by itself, so everything else must be
 * what the build tool really uses.
 */
export function hardenedSpawn(
  cwd: string,
  args: readonly string[],
  extraEnv: NodeJS.ProcessEnv = {},
): SpawnSyncReturns<string> {
  const git = resolveGit(cwd, process.env.PATH ?? "");
  if (git === undefined) throw new Error("no trusted git on PATH");
  return spawnSync(git, [...args], {
    cwd, env: { ...builtEnv(cwd), ...extraEnv }, encoding: "utf-8", stdio: ["ignore", "pipe", "pipe"],
  });
}

export function listFiles(dir: string): string[] {
  return fs.readdirSync(dir, { withFileTypes: true }).flatMap((entry) =>
    entry.isDirectory() ? listFiles(path.join(dir, entry.name)) : [path.join(dir, entry.name)],
  );
}

export function tsxCli(): string {
  return path.join(packageRoot, "node_modules", "tsx", "dist", "cli.mjs");
}

export function allToolchains(): Set<string> {
  return unreadableCIWorkflowChange().toolchains;
}

/** Run fn with the proxy variables removed from this process. */
export function withoutProxies<T>(fn: () => T): T {
  const saved = PROXY_VARIABLES.map((key) => [key, process.env[key]] as const);
  for (const key of PROXY_VARIABLES) delete process.env[key];
  try {
    return fn();
  } finally {
    for (const [key, value] of saved) restore(key, value);
  }
}

/**
 * The fail-closed fallback also answers "full rebuild", so a test that
 * checks only that answer cannot tell a read patch from an unreadable one.
 * This checks that the hardened git really read the edit's hunk.
 */
/**
 * Record `newTree` as the root tree of the commit whose tree is `oldTree`.
 * Git takes a commit's tree from .git/objects/info/commit-graph instead of
 * reading the commit object, and does not check the file's trailing
 * checksum when it loads it, so swapping the 20 bytes is enough.
 */
export function forgeCommitGraphTree(h: Hostile, oldTree: string, newTree: string): void {
  const graph = path.join(h.dir, ".git", "objects", "info", "commit-graph");
  const data = fs.readFileSync(graph);
  const oldId = Buffer.from(oldTree, "hex");
  const newId = Buffer.from(newTree, "hex");
  expect([oldId.length, newId.length], "SHA-1 tree ids").toEqual([20, 20]);
  const at = data.indexOf(oldId);
  expect(at, "the tree is recorded").toBeGreaterThanOrEqual(0);
  expect(data.indexOf(oldId, at + 1), "the tree is recorded once").toBe(-1);
  newId.copy(data, at);
  // Git writes the file read-only. Root writes over that anyway; a CI
  // runner's user cannot, so make it writable first.
  fs.chmodSync(graph, 0o600);
  fs.writeFileSync(graph, data);
}

/** One hardening layer by itself: the hardened environment plus `extraEnv`. */
export function layerOutput(h: Hostile, args: string[], extraEnv: NodeJS.ProcessEnv = {}): string {
  const result = hardenedSpawn(h.dir, args, extraEnv);
  expect(result.status, result.stderr).toBe(0);
  return result.stdout;
}

export function expectReadCIEdit(h: Hostile, label: string): void {
  const patch = getFileDiff(h.dir, "base", CI);
  expect(patch, `${label}: the patch was unreadable`).not.toBeNull();
  expect(patch, label).toContain("+    runs-on: ubuntu-24.04\n");
  expect(analyzeCIWorkflowChanges(h.dir, "base").requiresFullRebuild, label).toBe(true);
}
