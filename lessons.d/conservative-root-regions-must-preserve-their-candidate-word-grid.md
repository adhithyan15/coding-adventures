---
category: Native extensions & FFI
---

# Conservative root regions must preserve their candidate word grid

Covering a readable stack span byte for byte does not prove that a conservative
collector will see every pointer-sized candidate. The collector starts each
region's word scan at that region's base. Splitting at an off-grid frame pointer
can divide a live pointer between scans even when no bytes were omitted.

Validate each partition against the original SP-relative word grid before
emitting it or resolving a mapped caller. Fall back from the current trusted
boundary on an off-grid link. A tail shorter than a complete frame record can
still contain a whole root word, so incomplete metadata must use the readable
remainder fallback rather than silently returning.

Exercise all tail lengths and absolute alignments with initialized owned buffers.
Pair actual local-heap live membership with cold-object reclamation, while
retaining existing tests that named slots survive and unnamed mapped locals are
reclaimed. Byte-coverage assertions and ambient native-stack survival alone can
both hide a candidate-word gap.
