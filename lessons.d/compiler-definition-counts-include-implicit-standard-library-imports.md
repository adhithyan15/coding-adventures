---
category: Rust
---

# Compiler definition counts include implicit standard library imports

The fixed Rust1.100 callback ran successfully and reported four definitions,
while the initial fixture policy expected only its crate root and explicit
function. The pinned compiler injects extern crate std and an edition prelude
use item before analysis. Read that exact injection implementation and explain
the two additional definitions before revising the fixed expectation. Keep
the check strict; do not substitute a count observed from arbitrary input.
Definition enumeration includes non-callables and compiler-created entries,
so a finite count cannot certify executable bodies or effect closure.
