---
category: Security boundaries
---

# Untrusted annotation fields must be snapshotted before validation and serialization

JavaScript arrays and objects can carry custom iterators, proxies, and getters.
Reading a field once to validate it and again to render it can accept a safe
value during checks and emit a different unsafe value afterward. A custom array
iterator can also yield records that were never counted or validated.

Snapshot the array length once, traverse by bounded numeric indexes, read each
candidate once, and read each untrusted field once into a local before checking
and using it. Keep source slicing and output generation tied to those snapshots.
Add stateful-getter and custom-iterator negative controls; a throwing getter
alone does not detect a getter that changes its answer on a later read.
