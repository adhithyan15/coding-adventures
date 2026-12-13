---
category: Testing & coverage
---

# A shared-context mismatch control must mutate a referenced crate identity

The first installed-context negative changed the first loaded crate hash. That
crate was absent from the callee reference table, so the strict subset check
correctly accepted it; loaded-but-unreferenced rows are deliberately retained
without claiming metadata authentication. The test expected a mismatch it had
not actually constructed.

Select an index actually present in the callee reference table, then mutate
only its matching extern-table hash. Preserve both independently valid nested
packets and require the combined receiver to reject their specific disagreement.
Do not strengthen a finite consistency predicate into an unsupported origin
claim merely to satisfy the broken control.
