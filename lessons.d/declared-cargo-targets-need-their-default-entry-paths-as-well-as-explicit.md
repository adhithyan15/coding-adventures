---
category: Workspace & package metadata
---

# Declared Cargo targets need their default entry paths as well as explicit paths

The first disabled-memo filtered run stopped before compiling because the new
sparse worktree copied Cargo manifests and explicit target paths, but missed
named test/example declarations that relied on Cargo's default paths. Metadata
parsing alone had not established that actual target discovery would succeed.

For every declared target without a path, materialize the exact tracked default
entry file: its named source file or named directory main file, and the default
binary entry where applicable. Check against the immutable Git tree; never
fabricate an empty target or modify another package manifest. Preserve the
initial discovery failure separately from expected semantic-red evidence, then
retry the frozen test-first source after the source closure is complete.
