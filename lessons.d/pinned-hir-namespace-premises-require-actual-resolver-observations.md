---
category: Rust
---

# Pinned HIR namespace premises require actual resolver observations

The first successful native use fixture returned six unknown namespace slots,
while the new coordinator had assumed zero. The pure receiver correctly kept
these: all three namespaces of an injected prelude glob and all three of a
nested container had present non-definition resolutions. The intended tuple,
macro, constant and function targets already matched independently.

Inspect the exact packet and pinned lowering/namespace APIs, then amend and
commit the specification before changing coordinator obligations. Keep the
native mapping and receiver strict. Require these explicit finite container
shapes, with any primitive-control unknown accounted for separately; never
map present unknowns to absent or infer a target from source spelling. A
compiler success and zero diagnostic errors do not establish prefix closure.

When updating inert controls for the observed injected glob, an old mutation
targeted a different row and no longer caused the intended missing-container
failure. Address fixture rows deliberately and retain exact finite container
counts as well as unknown-slot shape checks; a partial lookalike must refuse.
