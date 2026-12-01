# TLS-F04f: Rust P-256 Field Multiplication API

## Status and scope

This document binds the Rust candidate to the mathematical contract in
[TLS-F04d](tls-p256-field-mul.md) and the bounded independent evidence in
[TLS-F04e](data/tls-p256-field-mul/README.md). It adds one method to the
existing `tls-p256-field` package. It is not an implementation or proof
claim.

The candidate adds canonical P-256 field multiplication only. It does not
add a public raw wide-product or reducer API, square, inverse, scalar or point
operations, ECDH, TLS behavior, a constant-time claim, or a timing claim.

## Public API

The crate keeps its existing representation and conversion API and adds only:

```rust
impl P256FieldElement {
    pub fn mul(&self, rhs: &Self) -> Self;
}
```

Both inputs are already canonical values in `[0,p)` because the four private
little-endian `u64` limbs can only be created by the strict existing decoder.
The method returns the unique canonical value `(a*b) mod p` in `[0,p)` and
cannot fail for legal values. The internal eight-limb product and five-limb
reducer state remain private.

## Candidate arithmetic

The product uses four-by-four schoolbook rows over the existing
`tls-limb-arithmetic::multiply_accumulate(LimbWidth::W64, ...)` operation.
For row `i`, initialize the full-limb carry to zero and visit `j=0..3`:

```text
(t[i+j], carry) = MAC(a[i], b[j], t[i+j], carry)
```

After the four cells, store `carry` in `t[i+4]`. The row-prefix invariant and
cell bound are those of F04d. The incoming and outgoing MAC carries are full
`u64` limbs; they must never be narrowed to a bit. At width 64 the exact
single-cell total is bounded by `2^128-1`, so the existing F03e3 operation's
`u128` intermediate is sufficient. A row must not silently overwrite a
nonzero untouched high cell.

Reduce all 512 product bits, most-significant first, with the F04d recurrence.
The reducer state `r` has four low limbs and `u=2r+e` is represented with a
fifth top bit. Compare all five limbs against `p`; if `u>=p`, subtract `p`
from the low four limbs with the checked true-borrow helper and subtract that
borrow from the top bit. Check that the resulting top bit is zero before
returning four limbs. If `u<p`, check that the top bit is already zero. These
checks prevent either the shift carry or subtraction underflow from being
silently truncated.

## Bounded public replay

The package BUILD runs the independent F04e Python oracle and then replays the
same exact ordered cases through the public `mul` method. Preserve the F04e
case order and ASCII row format, including the trailing LF for each receipt
row. Pin these independent receipts from `cases.json`:

| Receipt | Rows | SHA-256 |
| --- | ---: | --- |
| Boundary inputs | 153 | `9686431ba7049647823b9fcb71c611bab43f2e7a5e48290a69d6fdefba1e69ce` |
| Boundary outputs | 153 | `96da8997b6d3a1fab4eab9d86cbfac760d906c88df7dede4bfe5a73fc48e93f8` |
| Sample inputs | 4,096 | `be2feba4746e6c2256ed290b74eaba6f5e7e4b660f7891624058e7e9e3f3abe0` |
| Sample outputs | 4,096 | `f2cce1983164a8aed1989fd44b9922a7c3e189b8411afe9bfdefeecc07a6a1a5` |
| Anchors | 3 | `bb4ac1bb732cb6bcf1d11672c12b33be0ecbde06e9907c55138e6d8629749cff` |

The public replay independently checks the candidate output bytes against
those expected receipts and verifies canonical output decoding. It is finite
candidate evidence, not exhaustive verification or a proof of the source.

Candidate-output mutation tests use the F04e witnesses and leave expected
outputs pinned while exercising actual candidate internals: dropping high
product limbs, losing the reducer's 257th bit, omitting conditional
subtraction, and truncating the MAC carry. Each mutant must produce the
fixture's distinct observed result at its named reached product witness.
The `>=` versus `>` control is a private reducer-step equality witness only;
it is not presented as a public-product mutation because F04e does not claim
that its state occurs in a canonical product scan.

Keep the existing 90% package source-coverage floor and scoped LLVM Tarpaulin
recipe. The Go build-tool registers the exact F04e `cases.json` and `oracle.py`
paths for `rust/tls-p256-field`, alongside the existing F04b paths, for
selection and fallback-cache hashing. No source proof, all-input claim,
constant-time property, target-portability claim, or curve/TLS conformance
follows from these checks.
