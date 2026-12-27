---
category: Rust
---

# A floating rustup alias can install a compiler during a version check

An installed numeric toolchain does not imply that the `stable` alias is present.
Invoking `rustc +stable --version` can cause rustup to download and install a newer
compiler before printing its version. That is not a read-only pin check.

Use the exact numeric toolchain in both commands and child environments, set
`RUSTUP_AUTO_INSTALL=0`, and verify the selected physical compiler identity before
dispatch. Do not count results from a newly resolved floating alias as results
from the intended pinned compiler. Preserve and audit existing tool identities
when correcting an accidental additive installation.
