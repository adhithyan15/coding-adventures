---
category: Testing & coverage
---

# Coverage profile counts include instrumented build scripts

A development coverage collector incorrectly assumed that four native test
executables produce exactly four raw LLVM profiles. Setting RUSTFLAGS for the
Cargo invocation also instrumented build scripts, so the fresh directory held
eight profiles. The assertion stopped reporting without changing source or tests.

Discover test executables from Cargo's compiler-artifact records, retain and hash
every fresh profile, and merge them before restricting llvm-cov to the selected
source files and native test objects. Record the actual raw-profile count rather
than using it as the test-executable count. Coverage outside those objects and
selected sources is not part of the reported library measurement.
