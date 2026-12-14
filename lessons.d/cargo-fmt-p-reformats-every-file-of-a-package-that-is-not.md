---
category: Rust
---

# cargo fmt -p reformats every file of a package that is not fmt-clean, not only the file you edited

**What went wrong.** After editing one test file in `ca-assurance-report`, I ran `cargo fmt -p coding_adventures_ca_assurance_report`. It rewrote 17 other source and test files that were not fmt-clean under the local toolchain, and the commit picked them all up. That package's BUILD has no `cargo fmt --check`, so nothing flagged it.

**The fix.** Before pushing, I restored the unrelated files from the parent commit and amended the unpushed commit, so it holds only the intended three files.

**What to do differently.**
- Format only the file you touched, for example `rustfmt --edition 2021 --check <file>`, unless the package's BUILD runs `cargo fmt --check`.
- Always read `git diff --stat` before committing.

