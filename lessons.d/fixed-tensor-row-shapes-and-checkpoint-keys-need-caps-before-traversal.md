---
category: Testing & coverage
---

# Fixed tensor row shapes and checkpoint keys need caps before traversal

Check the bounded outer row count and each immutable row's exact width before
converting or iterating any cell. For a data-only checkpoint, check the root
key count before enumerating keys, then layer and matrix dimensions before
visiting values or serializing JSON. A later size check does not bound earlier
traversal or allocation.
