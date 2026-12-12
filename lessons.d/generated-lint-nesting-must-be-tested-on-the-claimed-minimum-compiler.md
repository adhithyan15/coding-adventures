---
category: Rust
---

# Generated lint nesting must be tested on the claimed minimum compiler

The no_std codec passed the first1.83 compatibility check before its generated
module was linked. Final archive compilation then correctly failed E0453:
Rust1.83 rejects the generator's inner deny(unsafe_code) beneath an outer
forbid, although pinned1.100 accepts that combination. Never carry an earlier
source's compatibility result across a generated-module/source change. Keep
canonical output and forbid intact, test the exact final source on the claimed
minimum, and update the committed contract before changing metadata. Actual
unit/doc/std-consumer checks passed on1.85; this establishes no claim about
untested intermediate compilers or complete capability honesty.
