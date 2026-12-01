---
category: Rust
---

# A new file-class rule must leave existing class behavior explicit

Adding `ProofSide` initially restricted `goal` records to `Claim`, which also changed the
existing `Library` behavior: `pif_claims` deliberately checks that a Library goal on an axiom
reaches the target-kind error. Scope a new class's restriction to that class unless the task
explicitly changes the other classes, and keep the old class regression tests in the focused
verification run.
