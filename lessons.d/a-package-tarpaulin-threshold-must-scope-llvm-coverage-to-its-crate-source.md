---
category: Testing & coverage
---

# A package Tarpaulin threshold must scope LLVM coverage to its crate source

Ubuntu CI run `46229751393`, job `141244858717`, passed all limb-arithmetic
tests but failed Tarpaulin's 90% gate at 0.46%. Selecting a package with `-p`
did not keep the virtual workspace's ptrace coverage denominator local; the
report included thousands of unrelated source files.

Use the LLVM engine and an include glob relative to Cargo's workspace root:
`tls-limb-arithmetic/src/*`. Run both `--lib --tests` and keep the package's
coverage floor. With CI-pinned Tarpaulin 0.37.2, the corrected local command
reported `tls-limb-arithmetic/src/lib.rs: 53/53` (100%). Do not lower the
threshold to compensate for workspace-wide source aggregation.
