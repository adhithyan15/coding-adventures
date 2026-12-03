---
category: Security boundaries
---

# Native artifact export must bound host allocations independently of artifact size

The first trusted exporter read each native-generated PDF/log completely and
retained both byte strings before copying them. A small native input can emit
an arbitrarily large artifact, so that moved an output-size-dependent allocation
into the host. Independent review reproduced `MemoryError` using a sparse
128 MiB test artifact with only the exporter child capped at 64 MiB address
space. Stream fixed-size chunks from validated regular descriptors, finish both
temporary copies before replacing outputs, and retain cleanup on copy failure.
A page-size cap would penalize legitimate long courses and does not address
the underlying unnecessary whole-file allocation.
