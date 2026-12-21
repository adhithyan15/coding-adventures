---
category: Testing & coverage
---

# Choose corruption fixtures by split rather than JSON key order

A shard corruption control selected the first manifest key, then iterated the
training split. Canonical JSON sorts keys, so that first file belonged to dev;
the training iterator correctly never touched it and the assertion failed.
Select the corrupted shard by its declared partition. Tests must target the
resource the operation actually consumes, not an incidental serialization order.
