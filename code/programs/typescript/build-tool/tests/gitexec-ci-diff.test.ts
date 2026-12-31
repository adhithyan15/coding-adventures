import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { getChangedFiles } from "../src/gitdiff.js";
import {
  CI_WORKFLOW_PATH as CI,
  analyzeCIWorkflowChanges,
  getFileDiff,
  isReadablePatch,
} from "../src/ci-workflow.js";
import { Hostile, allToolchains, expectReadCIEdit, tempDir } from "./gitexec-fixtures.js";

describe("CI workflow change classification", () => {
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

  it("a missing ci.yml blob forces a full rebuild", () => {
    const h = new Hostile().ciEdit();
    const blob = h.git("rev-parse", `HEAD:${CI}`);
    h.claimPartialClone(h.dir);
    h.dropObject(blob);
    expect(getChangedFiles(h.dir, "base")).toContain(CI);
    expect(getFileDiff(h.dir, "base", CI)).toBeNull();
    expect(analyzeCIWorkflowChanges(h.dir, "base").requiresFullRebuild).toBe(true);
  });
});
