import { describe, expect } from "@coding-adventures/test-bootstrap";
import { execFile, type SpawnSyncReturns } from "node:child_process";
import * as fs from "node:fs";
import * as net from "node:net";
import * as path from "node:path";
import { promisify } from "node:util";
import { diffCommits, gitArgs } from "../src/gitexec.js";
import { getChangedFiles } from "../src/gitdiff.js";
import { getFileDiff } from "../src/ci-workflow.js";
import {
  failedOnMissing,
  posixOnly,
  Hostile,
  hardenedSpawn,
  withoutProxies,
} from "./gitexec-fixtures.js";

// -- 3. Planted programs -----------------------------------------------------

describe("planted programs", () => {
  posixOnly("a patch diff runs no external diff or textconv", () => {
    const h = new Hostile();
    for (const key of ["diff.external", "diff.trap.textconv"]) {
      h.git("config", key, h.trap);
      h.write(".git/info/attributes", "* diff=trap\n");
      h.plain(["diff", "--unified=0", "base...HEAD", "--", "code/packages/typescript/demo/ci.txt"]);
      expect(h.tripped(), `negative control: ${key} did not fire`).toBe(true);
      const patch = getFileDiff(h.dir, "base", "code/packages/typescript/demo/ci.txt");
      expect(patch).toContain("+two");
      expect(h.tripped(), `the build tool's patch diff ran ${key}`).toBe(false);
      h.git("config", "--unset", key);
    }
  });

  posixOnly("the change list runs no fsmonitor", () => {
    const h = new Hostile();
    h.git("config", "core.fsmonitor", h.trap);
    h.plain(["diff", "--name-only"]);
    expect(h.tripped(), "negative control: core.fsmonitor did not fire").toBe(true);
    // runGit refuses a working-tree diff outright, so check the -c layer by
    // itself with the same arguments and environment.
    const layer = hardenedSpawn(h.dir, gitArgs("diff", "--name-only"));
    expect(layer.status).toBe(0);
    expect(h.tripped(), "the hardened arguments ran core.fsmonitor").toBe(false);
    expect(getChangedFiles(h.dir, "base")).toEqual([
      "code/packages/typescript/demo/BUILD",
      "code/packages/typescript/demo/ci.txt",
    ]);
    expect(h.tripped()).toBe(false);
  });

  posixOnly("no diff reads the working tree", () => {
    const h = new Hostile();
    h.git("commit", "--allow-empty", "-qm", "fix..thing");
    h.git("config", "filter.t.clean", h.trap);
    h.write(".git/info/attributes", "* filter=t\n");
    const stale = path.join(h.dir, "code/packages/typescript/demo/ci.txt");
    const makeStale = () => fs.utimesSync(stale, 1, 1);
    makeStale();
    h.plain(["diff", "--name-only"]);
    expect(h.tripped(), "negative control: filter.t.clean did not run").toBe(true);
    for (const shape of [["-G", "x", "HEAD", "--"], [":/fix..thing", "--"]]) {
      makeStale();
      h.plain(["diff", "--name-only", ...shape]);
      expect(h.tripped(), `negative control: ${shape.join(" ")} did not reach the work tree`).toBe(true);
    }
    for (const base of ["base", ":/fix..thing", "HEAD^{/fix..thing}", "-G", "--cached", "x..y",
      "--default=HEAD", "--all", "", "-", "--output=x"]) {
      for (const mergeBase of [true, false]) {
        makeStale();
        diffCommits(h.dir, base, "HEAD", ["--name-only"], { mergeBase });
        expect(h.tripped(), `diffCommits(${JSON.stringify(base)}) ran the clean filter`).toBe(false);
      }
    }
    for (const optionLike of ["-G", "--default=HEAD", "--all", "--output=x"]) {
      expect(diffCommits(h.dir, optionLike, "HEAD", ["--name-only"]).ok).toBe(false);
    }
    expect(fs.existsSync(path.join(h.dir, "x"))).toBe(false);
    const result = diffCommits(h.dir, "base", "HEAD", ["--name-only"]);
    expect(result.ok).toBe(true);
    expect(result.stdout.toString("utf-8")).toContain("ci.txt");
  });
});

// -- 4. No fetch ---------------------------------------------------------------

/** Makes h a partial clone whose upload-pack is the trap, drops one tree, and returns its id. */
function partialCloneWithTrappedUploadPack(h: Hostile): string {
  const tree = h.git("rev-parse", "HEAD:code/packages/typescript/demo");
  h.claimPartialClone(h.dir);
  h.git("config", "remote.origin.uploadpack", h.trap);
  h.git("config", "protocol.file.allow", "always");
  h.dropObject(tree);
  h.plain(["diff", "--name-only", "base...HEAD", "--"]);
  expect(h.tripped(), "negative control: a plain diff did not lazy-fetch").toBe(true);
  return tree;
}

describe("no fetch", () => {
  posixOnly("no lazy fetch runs upload-pack", () => {
    const h = new Hostile();
    const tree = partialCloneWithTrappedUploadPack(h);
    expect(getChangedFiles(h.dir, "base")).toEqual([]);
    expect(h.tripped(), "the build tool's git lazy-fetched, running upload-pack").toBe(false);
    const result = diffCommits(h.dir, "base", "HEAD", ["--name-only"]);
    expect(result.ok).toBe(false);
    expect(failedOnMissing(result.stderr, tree), result.stderr).toBe(true);
    expect(h.tripped()).toBe(false);
  });

  posixOnly("each fetch layer holds on its own", () => {
    const h = new Hostile();
    const tree = partialCloneWithTrappedUploadPack(h);
    const diff = (overrides: Record<string, string>): [SpawnSyncReturns<string>, boolean] => {
      const result = hardenedSpawn(h.dir, gitArgs("diff", "--name-only", "base", "HEAD", "--"), overrides);
      return [result, h.tripped()];
    };
    // Control: with both layers off, the rest of the hardening does not stop
    // the fetch. So a refusal below is that one layer's own.
    const [, controlTripped] = diff({ GIT_NO_LAZY_FETCH: "0", GIT_ALLOW_PROTOCOL: "file" });
    expect(controlTripped, "control: the hardened git with both layers off did not fetch").toBe(true);
    const layers: Array<[string, string, string, string]> = [
      ["GIT_NO_LAZY_FETCH", "GIT_ALLOW_PROTOCOL", "file", "lazy fetching disabled"],
      ["GIT_ALLOW_PROTOCOL", "GIT_NO_LAZY_FETCH", "0", "not allowed"],
    ];
    for (const [kept, dropped, value, reason] of layers) {
      const [result, tripped] = diff({ [dropped]: value });
      const stderr = String(result.stderr);
      if (kept === "GIT_NO_LAZY_FETCH" && tripped && !stderr.includes(reason)) {
        // A git without GIT_NO_LAZY_FETCH (before 2.44, unless backported)
        // fetches: only the protocol layer protects it, which the next pass
        // checks. Say so rather than pass quietly.
        console.warn("this git ignores GIT_NO_LAZY_FETCH");
        continue;
      }
      expect(result.status, `${kept} alone: git succeeded`).not.toBe(0);
      expect(tripped, `${kept} alone did not stop upload-pack`).toBe(false);
      // Gits from 2.56 refuse under GIT_NO_LAZY_FETCH without a word and name
      // only the missing object.
      expect(
        stderr.includes(reason) || (kept === "GIT_NO_LAZY_FETCH" && stderr.includes(tree)),
        `${kept} alone failed for another reason: ${stderr}`,
      ).toBe(true);
    }
  });

  posixOnly("makes no https request", async () => {
    const h = new Hostile();
    let connections = 0;
    const server = net.createServer((socket) => {
      connections += 1;
      socket.destroy();
    });
    await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
    try {
      const port = (server.address() as net.AddressInfo).port;
      const victim = path.join(h.root, "victim");
      fs.writeFileSync(victim, "victim-original");
      const blob = h.git("rev-parse", "base:code/packages/typescript/demo/ci.txt");
      h.claimPartialClone(`https://127.0.0.1:${port}/repo`);
      h.git("config", "http.cookieFile", victim);
      h.git("config", "http.saveCookies", "true");
      h.git("config", "http.sslVerify", "false");
      h.dropObject(blob);
      // The control runs asynchronously so this process can accept the
      // connection while git waits on it.
      await promisify(execFile)("git", [
        "diff", "--unified=0", "base...HEAD", "--", "code/packages/typescript/demo/ci.txt",
      ], {
        cwd: h.dir, env: { ...h.env, GIT_ALLOW_PROTOCOL: "https", GIT_TERMINAL_PROMPT: "0" }, timeout: 30_000,
      }).catch(() => undefined);
      await new Promise((resolve) => setTimeout(resolve, 300));
      expect(connections, "negative control: a plain diff did not try to fetch over https").toBeGreaterThan(0);
      connections = 0;
      // The build tool's git runs synchronously: a connection would wait in
      // the listen backlog, git would wait on it, and the timeout ends both.
      const patch = withoutProxies(() =>
        getFileDiff(h.dir, "base", "code/packages/typescript/demo/ci.txt", 5_000),
      );
      expect(patch).toBeNull();
      await new Promise((resolve) => setTimeout(resolve, 300));
      expect(connections, "the build tool's git made an https connection").toBe(0);
      expect(fs.readFileSync(victim, "utf-8")).toBe("victim-original");
    } finally {
      await new Promise((resolve) => server.close(resolve));
    }
  });
});

// -- 5. Submodules -------------------------------------------------------------

describe("submodules", () => {
  posixOnly("a submodule diff starts no unhardened child", () => {
    const h = new Hostile();
    const sub = path.join(h.root, "sub");
    fs.mkdirSync(sub);
    h.gitIn(sub, "init", "-q", "-b", "main");
    fs.writeFileSync(path.join(sub, "f.txt"), "a\n");
    h.gitIn(sub, "add", "-A");
    h.gitIn(sub, "commit", "-qm", "a");
    h.git("-c", "protocol.file.allow=always", "submodule", "add", "-q", sub, "vendored");
    h.git("commit", "-qm", "add submodule");
    h.git("branch", "-f", "base");
    const vendored = path.join(h.dir, "vendored");
    fs.writeFileSync(path.join(vendored, "f.txt"), "b\n");
    h.gitIn(vendored, "commit", "-qam", "change inside");
    h.git("commit", "-qam", "bump submodule");
    h.git("config", "diff.submodule", "diff");
    h.gitIn(vendored, "config", "diff.external", h.trap);
    h.plain(["diff", "--no-ext-diff", "base...HEAD", "--", "vendored"]);
    expect(h.tripped(), "negative control: the submodule child diff did not run diff.external").toBe(true);
    expect(getFileDiff(h.dir, "base", "vendored")).not.toBeNull();
    expect(h.tripped(), "the build tool's diff started an unhardened submodule child diff").toBe(false);
    // Each of the two layers keeps the child diff from starting by itself.
    const full = gitArgs("diff", "base", "HEAD", "--", "vendored");
    const withoutConfig = full.filter((_, i) => !(
      (full[i] === "-c" && full[i + 1] === "diff.submodule=short") ||
      (full[i] === "diff.submodule=short" && full[i - 1] === "-c")));
    const withoutOption = full.filter((arg) => arg !== "--submodule=short");
    for (const [label, args] of [["-c diff.submodule=short", withoutConfig], ["--submodule=short", withoutOption]] as const) {
      expect(args.length, label).toBeLessThan(full.length);
      const result = hardenedSpawn(h.dir, args);
      // A git that failed to start would also leave the trap unfired.
      expect(result.status, `without ${label}`).toBe(0);
      expect(h.tripped(), `without ${label}`).toBe(false);
    }
    // Control: with both layers dropped, the same spawn (same resolved git,
    // same built environment) does start the child diff, so the checks
    // above test the layers and not a git that could not run.
    const withoutBoth = withoutConfig.filter((arg) => arg !== "--submodule=short");
    expect(withoutBoth.length).toBe(full.length - 3);
    expect(hardenedSpawn(h.dir, withoutBoth).status).toBe(0);
    expect(h.tripped(), "negative control: no layer, yet the child diff did not run").toBe(true);
  });
});
