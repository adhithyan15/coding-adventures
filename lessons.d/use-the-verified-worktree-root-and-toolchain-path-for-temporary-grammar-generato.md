---
category: Rust
---

# Use the verified worktree root and toolchain path for temporary grammar generators

A generator command used repository-relative paths while its working directory
was already the Rust workspace, and assumed cargo was on the login PATH. The
move and invocation failed before compilation. Source and generated tables were
unaffected.

Resolve temporary generator paths from the verified worktree root, and use the
selected toolchain's explicit bin directory in PATH. Keep generators outside the
package whose missing generated projections they are intended to produce.
