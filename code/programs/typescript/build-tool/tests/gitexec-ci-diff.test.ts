import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { execFileSync, spawnSync } from "node:child_process";
import * as fs from "node:fs";
import * as path from "node:path";
import { diffCommits, gitArgs } from "../src/gitexec.js";
import { getChangedFiles } from "../src/gitdiff.js";
import {
  CI_WORKFLOW_PATH as CI,
  analyzeCIWorkflowChanges,
  analyzeCIWorkflowPatch,
  getFileDiff,
  isReadablePatch,
} from "../src/ci-workflow.js";
import {
  packageRoot,
  posixOnly,
  Hostile,
  tempDir,
  restore,
  hardenedSpawn,
  tsxCli,
  allToolchains,
  forgeCommitGraphTree,
  layerOutput,
  expectReadCIEdit,
} from "./gitexec-fixtures.js";

// -- 6. Fail closed --------------------------------------------------------------

describe("fail closed", () => {
  it("an unreadable ci.yml patch forces a full rebuild", () => {
    const notARepo = tempDir();
    expect(getFileDiff(notARepo, "base", CI)).toBeNull();
    const change = analyzeCIWorkflowChanges(notARepo, "base");
    expect(change.requiresFullRebuild).toBe(true);
    expect(change.toolchains).toEqual(allToolchains());
    expect(allToolchains().size).toBeGreaterThan(10);
  });

  it("a shared ci.yml edit needs a full rebuild in a clean repo", () => {
    const h = new Hostile().ciEdit();
    expectReadCIEdit(h, "clean repo");
  });

  posixOnly("color config cannot hide ci.yml lines", () => {
    const h = new Hostile().ciEdit();
    for (const key of ["color.diff", "color.ui"]) {
      h.git("config", key, "always");
      const { out } = h.plain(["diff", "--unified=0", "base...HEAD", "--", CI]);
      expect(out, `negative control: ${key} did not color`).toContain("\x1b[");
      expectReadCIEdit(h, key);
      h.git("config", "--unset", key);
    }
  });

  it("inter-hunk context cannot fuse ci.yml hunks", () => {
    // diff.interHunkContext fuses nearby hunks even under --unified=0, and
    // the unchanged lines between them become context. A setup-python bump
    // and a shared "run:" edit two lines below then read as one python-only
    // hunk, and ci.yml no longer forces a full rebuild.
    const h = new Hostile().ciEdit();
    const steps = (version: string, run: string): string =>
      "jobs:\n  a:\n    steps:\n" +
      `      - uses: actions/setup-python@${version}\n` +
      "        name: x\n" +
      `        run: ${run}\n`;
    h.write(CI, steps("v5", "echo hi"));
    h.git("commit", "-qam", "ci base");
    h.git("branch", "-f", "base");
    h.write(CI, steps("v6", "./evil.sh"));
    h.git("commit", "-qam", "ci edit");
    expect(analyzeCIWorkflowChanges(h.dir, "base").requiresFullRebuild).toBe(true);
    h.git("config", "diff.interHunkContext", "5");
    const { out: fused } = h.plain(["diff", "--unified=0", "base...HEAD", "--", CI]);
    expect(fused.split("\n@@ ").length - 1, `negative control: no fusion\n${fused}`).toBe(1);
    expect(analyzeCIWorkflowPatch(fused).requiresFullRebuild, "negative control").toBe(false);
    const patch = getFileDiff(h.dir, "base", CI);
    expect(patch).not.toBeNull();
    expect((patch ?? "").split("\n@@ ").length - 1, patch ?? "").toBe(2);
    expect(analyzeCIWorkflowChanges(h.dir, "base").requiresFullRebuild).toBe(true);
  });

  it("a forged commit-graph cannot swap a commit's tree", () => {
    // A planted commit-graph that records the base's tree for HEAD makes the
    // diff between the two commit ids (the only diff shape diffCommits
    // runs) list nothing, while git exits 0.
    const h = new Hostile().ciEdit();
    const [baseId, headId] = [h.git("rev-parse", "base"), h.git("rev-parse", "HEAD")];
    const [headTree, baseTree] = [h.git("rev-parse", "HEAD^{tree}"), h.git("rev-parse", "base^{tree}")];
    h.git("commit-graph", "write", "--reachable");
    forgeCommitGraphTree(h, headTree, baseTree);
    const { out, ok } = h.plain(["diff", "--name-only", baseId, headId, "--"]);
    expect(ok && out === "", `negative control: ${out}`).toBe(true);
    expect(getChangedFiles(h.dir, "base")).toEqual([CI]);
    expectReadCIEdit(h, "forged commit-graph");
    // Each layer is needed. Without the -c setting the graph is on by
    // default; an inherited GIT_TEST_COMMIT_GRAPH=1 that won over the
    // environment override would make git ignore core.commitGraph=false.
    const full = gitArgs("diff", "--name-only", baseId, headId, "--");
    const at = full.indexOf("core.commitGraph=false");
    expect(at).toBeGreaterThan(0);
    const withoutConfig = [...full.slice(0, at - 1), ...full.slice(at + 1)];
    expect(layerOutput(h, withoutConfig), "without core.commitGraph=false").toBe("");
    expect(layerOutput(h, full, { GIT_TEST_COMMIT_GRAPH: "1" }), "GIT_TEST_COMMIT_GRAPH=1").toBe("");
    expect(layerOutput(h, full)).toBe(`${CI}\n`);
    // The build tool's own override wins over an inherited value.
    const saved = process.env.GIT_TEST_COMMIT_GRAPH;
    process.env.GIT_TEST_COMMIT_GRAPH = "1";
    try {
      expect(getChangedFiles(h.dir, "base")).toEqual([CI]);
    } finally {
      restore("GIT_TEST_COMMIT_GRAPH", saved);
    }
  });

  it("grafts cannot hide committed changes", () => {
    // .git/info/grafts rewrites a commit's parents for rev-parse, merge-base
    // and diff alike. Giving the base the branch's first commit as a parent
    // moves the merge base forward, and the three-dot diff drops that
    // commit's changes (ci.yml included) while exiting 0.
    //
    //   honest:  P <- base <- X <- HEAD        grafted:  P <- X <- base
    //                                                         ^-- HEAD
    //
    // X also gets base's old parent P, or base and X would be each other's
    // ancestors. Git walks such a cycle by commit date, so the control would
    // pass or fail with the second the commits happened to land in (it did on
    // Windows CI, where the commits share a timestamp).
    const h = new Hostile().ciEdit();
    const other = "code/packages/typescript/other/x.txt";
    h.write(other, "x\n");
    h.git("add", "-A");
    h.git("commit", "-qm", "second package");
    const [base, x, parent] = ["base", "HEAD~1", "base~1"].map((rev) => h.git("rev-parse", rev));
    h.write(".git/info/grafts", `${base} ${x}\n${x} ${parent}\n`);
    const { out, ok } = h.plain(["diff", "--name-only", "base...HEAD", "--"]);
    expect(ok, "negative control").toBe(true);
    expect(out, "negative control").toBe(`${other}\n`);
    expect(getChangedFiles(h.dir, "base")).toEqual([CI, other]);
    expect(analyzeCIWorkflowChanges(h.dir, "base").requiresFullRebuild).toBe(true);
  });

  posixOnly("a binary attribute cannot hide ci.yml lines", () => {
    const h = new Hostile().ciEdit();
    const cases: Array<[string, string[] | null]> = [
      [`${CI} -diff\n`, null],
      [`${CI} diff=bin\n`, ["diff.bin.binary", "true"]],
    ];
    for (const [attributes, config] of cases) {
      h.write(".git/info/attributes", attributes);
      if (config) h.git("config", ...config);
      const { out } = h.plain(["diff", "--unified=0", "base...HEAD", "--", CI]);
      expect(out, `negative control: ${attributes}`).toContain("Binary files");
      expectReadCIEdit(h, attributes);
    }
  });

  posixOnly("a relocated work tree cannot empty answers", () => {
    const h = new Hostile().ciEdit();
    h.git("config", "core.worktree", path.dirname(h.dir));
    h.git("config", "diff.relative", "true");
    const { out, ok } = h.plain(["diff", "--name-only", "base...HEAD", "--"]);
    expect(ok && out === "", "negative control").toBe(true);
    expect(getChangedFiles(h.dir, "base")).toEqual([CI]);
    expectReadCIEdit(h, "relocated work tree");
    // Each of the two layers keeps the answer whole by itself.
    for (const dropped of ["--work-tree=.", "--no-relative"]) {
      const args = gitArgs("diff", "--name-only", "base", "HEAD", "--").filter((arg) => arg !== dropped);
      const result = hardenedSpawn(h.dir, args);
      expect(result.status, `without ${dropped}`).toBe(0);
      expect(result.stdout, `without ${dropped}`).toBe(`${CI}\n`);
    }
  });

  it("tells a readable patch from a header without a hunk", () => {
    expect(isReadablePatch("")).toBe(true);
    expect(isReadablePatch("diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1 +1 @@\n-a\n+b\n")).toBe(true);
    expect(isReadablePatch("diff --git a/x b/x\nBinary files a/x and b/x differ\n")).toBe(false);
    expect(isReadablePatch("diff --git a/x b/x\nold mode 100644\nnew mode 100755\n")).toBe(false);
  });

  it("an empty patch for a listed ci.yml forces a full rebuild", () => {
    // The CLI asks only after git listed ci.yml as changed, so an empty patch
    // here means the read went wrong, not that nothing changed. A repo whose
    // ci.yml did not change gives git's empty answer for real.
    const h = new Hostile();
    expect(getFileDiff(h.dir, "base", CI)).toBe("");
    const change = analyzeCIWorkflowChanges(h.dir, "base");
    expect(change.requiresFullRebuild).toBe(true);
    expect(change.toolchains).toEqual(allToolchains());
  });

  posixOnly("a mode-only ci.yml change forces a full rebuild", () => {
    const h = new Hostile().ciEdit();
    h.git("branch", "-f", "base");
    h.git("update-index", "--chmod=+x", CI);
    h.git("commit", "-qm", "mode only");
    expect(getFileDiff(h.dir, "base", CI)).toBeNull();
    const change = analyzeCIWorkflowChanges(h.dir, "base");
    expect(change.requiresFullRebuild).toBe(true);
    expect(change.toolchains).toEqual(allToolchains());
  });

  it("a missing ci.yml blob forces a full rebuild", () => {
    const h = new Hostile().ciEdit();
    const blob = h.git("rev-parse", `HEAD:${CI}`);
    h.claimPartialClone(h.dir);
    h.dropObject(blob);
    expect(getChangedFiles(h.dir, "base")).toContain(CI);
    expect(getFileDiff(h.dir, "base", CI)).toBeNull();
    expect(analyzeCIWorkflowChanges(h.dir, "base").requiresFullRebuild).toBe(true);
  });

  posixOnly("a blocked step ends diffCommits at once", () => {
    const h = new Hostile();
    const fifo = path.join(h.root, "include.fifo");
    execFileSync("mkfifo", [fifo]);
    h.git("config", "include.path", fifo);
    const started = Date.now();
    const result = diffCommits(h.dir, "base", "HEAD", ["--name-only"], { timeoutMs: 500 });
    expect(result.ok).toBe(false);
    expect(result.timedOut).toBe(true);
    expect(Date.now() - started).toBeLessThan(1_400);
  });

  posixOnly("a blocking config include times out to a full rebuild", () => {
    const h = new Hostile().ciEdit();
    const fifo = path.join(h.root, "include.fifo");
    execFileSync("mkfifo", [fifo]);
    h.git("config", "include.path", fifo);
    const started = Date.now();
    const change = analyzeCIWorkflowChanges(h.dir, "base", 1_000);
    expect(change.requiresFullRebuild).toBe(true);
    expect(change.toolchains).toEqual(allToolchains());
    // One timeout in all: no later step or two-dot retry waits again.
    expect(Date.now() - started).toBeLessThan(1_900);
    // The change list fails the same way, once.
    const listStarted = Date.now();
    expect(getChangedFiles(h.dir, "base", 1_000)).toEqual([]);
    expect(Date.now() - listStarted).toBeLessThan(1_900);
  });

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
