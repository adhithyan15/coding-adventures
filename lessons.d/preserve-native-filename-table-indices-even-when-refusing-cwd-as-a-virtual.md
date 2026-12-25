---
category: Testing & coverage
---

# Preserve native filename table indices even when refusing CWD as a virtual file

Independent security review caught a MEDIUM format-correspondence error after
all 248 related tests passed. The mapping-prefix spec and fixtures assumed
that excluding the reported CWD meant rebasing subsequent filename indices.
The implementation bounded against `len(labels)-1` and described raw0 as
label1, while rejecting the last valid raw file index.

The pinned native reader retains CWD at index0, passes the complete table into
the mapping reader and selects `table[I]` directly. Preserve raw indices and
bound against the complete table length. A narrow profile can refuse CWD0
explicitly; it must not shift later indices. Correct the spec before the code,
and add literal table[CWD,first,last] controls: raw1 selects first, raw2 selects
last, raw0 explicitly refuses and raw3 is out of bounds. Also test the full
table's final valid index.

Trace the complete producer-to-consumer index space and independently pin its
boundary values. High coverage and fixtures generated from the same mistaken
premise do not establish format correspondence. Keep the failed review head
distinct from a corrected/reviewed result; do not inspect actual artifacts or
push until the correction passes re-review.
