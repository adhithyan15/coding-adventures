---
category: Testing & coverage
---

# Compare an inserted import in its actual position before asserting source preservation

A reviewer assumed the sole MappingProxyType import was appended after the
original import list. The executed equality assertion failed because the import
was correctly inserted immediately before ver35_export. This was a proof-premise
error, not a production finding. Read the actual import block, remove only the
one expected inserted import, require the remaining ordered imports to equal
the original, and rerun the complete scope/source proof. The corrected full
proof passed without source changes; the failed assertion is not a pass.
