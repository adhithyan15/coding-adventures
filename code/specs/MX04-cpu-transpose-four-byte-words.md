# MX04 — Four-byte words in CPU trailing swaps

When `matrix-cpu` recognizes a permutation with an identity prefix followed
by a swap of the final two axes, a four-byte element is copied as one raw
four-byte word. The tiled row-major mapping sends the source word `r*C+c`
to `c*R+r` within each independent `R` by `C` plane. The recognized shape,
permutation and source prefix are the same as for the existing tiled path.
Its empty result is returned before the plane loop. Other element sizes
continue to use the existing tiled byte copies. Other permutations continue
to use the existing general evaluator.

The word copy preserves byte order and all bit patterns for F32 and I32.
Existing request admission and bounds, byte extents, staged output, and
input/output buffer alias behavior continue to apply. The specialization
requires no alignment beyond byte alignment and leaves the wire unchanged.

Compare both `336 × 1344` orders, partial tiles, and multiple planes with
an independent output-order oracle. Include signed zero, subnormals, NaN
payloads, ordinary integer words, unaligned source prefixes, zero extents,
and the established malformed and general-permutation behavior. Measure
any performance effect separately from training correctness.
