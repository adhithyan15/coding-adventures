# LANG46k: Precise Walk Word Boundaries

## Status

Proposed contract for bounded frame-pointer root walking. The walker is an
optimization of conservative root discovery: malformed or incomplete frame
geometry must preserve every readable candidate word in the untrusted stack
portion that falls back to conservative scanning.

## Contract

The caller supplies a readable byte span `[sp, base)`. It does not promise that
`sp`, the initial frame pointer, or any link in the frame chain has the
alignment of a machine word. The walker may read frame-record words with
unaligned loads, but conservative regions are consumed by `FlatHeap` in
pointer-sized words starting at each region's own base. Therefore, covering
every byte with one or more regions does not by itself guarantee that every
candidate word is examined: splitting the span at an unaligned address can
divide a word between scans.

For the 64-bit ABI, conservative candidate words use the grid beginning at
`sp`, at offsets `0, 8, 16, ...` whose complete eight bytes lie in `[sp, base)`.
For a portion that falls back to conservative scanning, the walk must provide
regions whose scans include each complete candidate word in full. Valid mapped
frames retain their existing precision contract: their named slots are roots,
and unnamed words are deliberately excluded. In particular, an incomplete
frame tail is not safe to discard merely because it is shorter than a complete
frame record: it may still contain a complete candidate word.

## Required fallback behavior

1. If the initial frame pointer is outside `[sp, base]`, or is not on the
   `sp`-relative eight-byte grid, conservatively scan the complete `[sp, base)`
   span and stop. Do not first split off a prefix at that pointer.
2. For a forward caller link in `(fp, base]`, if the link is not on the
   current frame pointer's eight-byte grid, stop walking before resolving its
   return address or partitioning the frame. Conservatively scan the remainder
   `[fp, base)` using the existing fallback path.
3. If the current frame pointer has fewer than sixteen readable bytes through
   `base`, stop walking through the existing remainder fallback at `[fp, base)`.
   Do not silently return without preserving the readable tail.
4. A frame pointer equal to `base` contributes no empty region. Existing
   bounds checks, chain termination, maximum-frame handling, precise mapped
   slots, and conservative unmapped frames retain their current behavior when
   frame boundaries satisfy the grid and full-record requirements.

## Safety and precision

All fallback reads remain within the caller-provided readable span. A malformed
link is never followed for memory access. Complete, valid mapped frames remain
precise: named slots are preserved and unnamed bytes in those mapped frames are
not added to conservative regions. Fallback may retain additional objects in
the current untrusted frame remainder; conservative retention is required to
avoid freeing a live object. Global roots and other root sources are unchanged.

The contract does not require alignment of the absolute stack address. The
word grid is relative to `sp`, matching `FlatHeap::mark_region`, which scans
each region in eight-byte increments from that region's base. Tests use owned,
fully initialized buffers and an actual local `FlatHeap` so the candidate-word
coverage and reclamation behavior are observable without relying on ambient
process-stack contents.
