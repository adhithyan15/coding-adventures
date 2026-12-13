---
category: Testing & coverage
---

# Scoped Rust validation must retain specification files read by conformance tests

The VER35 runtime merge check copied its22-package Rust dependency closure and
grammar assets into a private workspace to avoid unrelated unavailable Cairo
dependencies. Two unit tests still failed because they read VER08b through a
manifest-relative path to check the failure registry and baseline table.
Copy the exact reviewed specification into the matching code/specs layout and
rerun the complete intended validation sequence. Preserve the tests and their
documentation checks rather than filtering them out or calling47/49 a pass.
