---
category: Workspace & package metadata
---

# Manual files outside sparse patterns can disappear on a later merge

Focused Cargo checks passed after tracked workspace manifests and source files
were manually materialized. A later ordinary merge reapplied the worktree's
older sparse definition, which still selected only the original narrow scope.
Cargo then stopped before compiling because a workspace manifest had vanished.

Persist the complete build closure in the owned worktree's sparse patterns,
rather than relying on files merely being present. Materialize exact bytes
from that branch's HEAD, verify the index and clean status after any merge,
and check build-tool dependencies as well as package dependencies. Preserve
the failed setup separately; it is not a compiler or semantic regression.
