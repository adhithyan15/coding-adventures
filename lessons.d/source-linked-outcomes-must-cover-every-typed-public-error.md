---
category: Rust
---

# Source-linked outcomes must cover every typed public error

What went wrong: a source-linked outcome ledger used an exhaustive match over a
public typed error enum, but did not account for a newly added error variant.
The suite then failed to compile before it could report any rows.

The fix gives each public error variant its own distinct observed status and
keeps unexpected variants on the mismatch path. When a public error enum
changes, review every outcome ledger and matcher that records its variants.
Never encode an internal error as success, a different rejection, or a
resource refusal just to preserve the previous status set.
