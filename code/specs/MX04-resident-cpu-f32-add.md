# MX04 — Direct resident CPU F32 addition

An ordinary CPU Add whose operands and output all declare the same
F32 shape can operate on their resident storage directly. When the
three buffer IDs are distinct, borrow both inputs read-only and the
destination exclusively from the executor's buffer store. Validate
all three backing extents before writing any word. Operate on the
declared prefixes of the resident byte buffers and preserve any
trailing bytes.

Decode each word as little-endian binary32, add using the existing
single binary32 addition, and write the result to the corresponding
destination word. A successful disjoint Add requires no per-op heap
allocation, host upload or download, or replacement destination.
The graph's allocator and observer still own their existing work.

The normal evaluator continues to handle other dtypes, nonmatching
descriptors and buffer aliases. A direct dispatch also requires each
descriptor's tensor ID to match its slot. In particular, an output that aliases
an input must still see original operand values. Failed direct extent
validation leaves all resident bytes intact.

Verify ordinary graph dispatch with independent dyadic reference
words, an allocation observer scoped to one Compute event, aliases,
misindexed tensor descriptors, and a too-short destination that
preserves its sentinel bytes. Replay
the resident MatMul and Add plan to keep whole-stage numerical and
fault boundaries visible. The optimization concerns Add's operand and
result staging. Other CPU kernels may use their own temporary storage.
