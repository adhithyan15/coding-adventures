---
category: Testing & coverage
---

# Source mutation qualification helpers must scope deliberate code execution

A Python negative-control runner compiles known source edits in memory so the
same public regression oracles can reject faulty implementations. Security
lint correctly flags that deliberate `exec`: explain the authority locally
rather than suppressing the rule for the package. Read only the specific
repository-owned module, accept no external mutation text, use fixed edits,
and keep the original source/module untouched.

Require each mutation anchor to be unique and require a named oracle
assertion to fail. Syntax errors, import errors and unrelated assertions are
failures of qualification, not detected mutants. Restore test bindings in a
`finally` block so one control cannot contaminate the next.

Run lint from the package using its configuration before recording a pass.
Sparse worktrees may hide the repository helper script; inspect the committed
blob and run a private copy with an explicit `--dir` rather than changing the
sparse closure merely to generate a lesson shard.
