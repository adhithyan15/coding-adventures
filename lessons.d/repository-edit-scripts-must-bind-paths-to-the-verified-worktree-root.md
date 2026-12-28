---
category: Repo policy / workflow reminders
---

# Repository edit scripts must bind paths to the verified worktree root

A split-authoring command was launched from the medical package directory while its script interpreted relative paths as repository-root paths. It created a nested code/specs tree and an unpublished spec commit in the wrong place. The attempted test command also exposed a missing teacher-registry source in the sparse cone. No branch was pushed.

Bind every mutation to an explicitly verified worktree root, run mutating shell batches with immediate failure on errors, inspect the resulting diff before committing, and populate the sparse cone with each test's declared source files. Preserve failed authoring output before correcting it. Never interpret a missing sparse path as a source-code defect.
