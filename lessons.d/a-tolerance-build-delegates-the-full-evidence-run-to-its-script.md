---
category: Rust
---

# A tolerance BUILD delegates the full evidence run to its script

For a crate with `excused-controls`, `gen-build` writes a call to
`warrant/check_evidence.sh` instead of a direct full positive evidence command.
The script runs that command, while BUILD still contains one separate command
per filtered sabotage control. Tests that count optimized evidence invocations
must assert those two templates separately: the direct positive plus negctls
for an ordinary crate, and the tolerance call plus negctls for an excusing
crate. Do not expect the full command to be duplicated in BUILD.
