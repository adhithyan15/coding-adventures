---
category: Rust
---

# Create artifact directories before selecting them as command working directories

A profiler preparation command selected a new output directory as its working
directory and tried to create that directory in its first shell statement. The
execution service resolves the working directory before running the shell, so
the command never started. Create and verify the directory from an existing
parent first, then dispatch commands with the new working directory. No build or
profile was produced by the rejected invocation.

The same prerequisite rule applies to relocated tools: this Valgrind prefix
needs its explicit `VALGRIND_LIB` even for a version query. Preserve that
environment on every invocation rather than assuming informational commands
work without the tool's installed libraries.

Likewise, keep Git status checks in the actual worktree: the external profiling
artifact directory deliberately has no Git repository.
