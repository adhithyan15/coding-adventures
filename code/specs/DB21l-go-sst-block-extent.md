# DB21l — Resolve an SST block handle into a bounded read extent

Add a standalone Go package to validate the physical read extent described by
a canonical SST block handle. Take the handle and a signed exclusive region
end. Use the checked uncompressed trailer's FramedSize for payload length
plus its trailer. Return a scalar extent with signed Offset, Length and End
suitable for an io.ReaderAt caller. Equality at the supplied end is allowed.

Refuse negative region ends and handles with the all-ones unset field.
Preserve typed lower size-limit errors. Compare the offset to the region end,
then compare the framed length against room remaining before any signed
conversion or addition. Use a typed extent error if the block begins or ends
outside the region. Any refusal returns a zero result. This package performs
no reads, allocation or effects. The caller selects the relevant region,
such as all bytes before the fixed table footer.

Verify independent unsigned and wide arithmetic oracles for the first block
and exact boundary, post-boundary trailer, large offsets, a tiny region,
oversized payload, negative end, reserved fields, and MaxInt64 arithmetic.
Run both build recipes, guided fuzz, race, negative controls, Linux/386
execution, Windows compilation and the exact dependency graph.

Backlog: https://github.com/adhithyan15/coding-adventures/issues/20846
