---
category: Rust
---

# Name owned stage-edit callback types in fault fixture tables

The P0d deep-CST fault table passed unit tests but failed all-target Clippy with type_complexity under -D warnings because its tuple array nested a callback signature. Name the narrow owned StageEdit function-pointer contract and StageCase tuple instead of suppressing the lint. Keep the callback limited to the owned returned CST and token snapshot; the alias does not grant a provider or process mutation hook. Run all-target lint after adding test-only fixtures, not just the shipping library check.
