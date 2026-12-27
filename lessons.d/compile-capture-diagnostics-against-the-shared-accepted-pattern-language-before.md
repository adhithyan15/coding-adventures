---
category: Testing & coverage
---

# Compile capture diagnostics against the shared accepted pattern language before timing

The first full-capture oracle test used `(a)+`, which SafeX deliberately
refuses: it does not retain the round history of a capture inside repetition.
A compile failure is not an oracle disagreement. The accepted test uses
`(a+)` and retains separate optional, empty and Unicode cases. Both cache
lifetimes must return exactly the same numbered group vectors as SafeX
before any timing is accepted. The initial compile also caught a missing test
import; build the exact diagnostic/test targets before creating a timing binary.

Run git operations from the worktree root and Cargo operations from the Rust
workspace, with stop-on-error enabled. A root-relative git path issued from
the Cargo directory failed staging; the shell originally continued to the
independent test anyway. Check every command result and do not infer that a
successful final command validated earlier staging, compilation or tests.

Create a profiler's scratch directory before passing it as a tool working
directory. A command cannot run its initial mkdir if the execution service
rejects the nonexistent cwd before launching the shell. Keep tool binaries
in a task-local prefix and validate a trivial profiling run before rebuilding
or drawing conclusions from application data.
