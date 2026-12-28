---
category: Workspace & package metadata
---

# Sparse qualification closures include tools invoked by BUILD

The first current-frontend BUILD attempt failed before frontend compilation:
the sparse checkout contained each leaf's Cargo dependency closure, but only
the entry files of the capability-analyzer CLI invoked by BUILD. Its sibling
Rust modules were absent. This was an incomplete qualification setup, not a
frontend test failure or a passed capability check.

Read the complete BUILD command list before freezing a sparse qualification
closure. Include the complete tracked source of every package named by a
`cargo run -p` step, along with its local dependencies and exact target entry
files. A populated shared target must not hide a missing source closure.
Retain the failed attempt separately, materialize immutable tracked files
without placeholders or manifest edits, then rerun the complete BUILD.
