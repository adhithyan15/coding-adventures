---
category: Testing & coverage
---

# An NPZ archive identity can differ when the same tensors are serialized in a different order

The full-corpus cache guard compared a run report's selected-checkpoint archive
hash against a separately saved student export. The arrays were identical, but
JAX dictionary ordering versus loader construction order changed NPZ member
order and therefore the serialized byte identity. Bind cache provenance to the
exact selected checkpoint named by the report, validate its safe relative path
and recorded hash, and compare schemas separately. Preserve both original
archives rather than silently relabeling either identity.
