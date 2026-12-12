# TLS Fixed-Width Limb Multiplication and Multiply-Accumulate

## Status and scope

This document specifies the mathematical contract for TLS-F03e. It
extends the fixed-width unsigned limb model in [TLS Fixed-Width Limb Add and
Subtract](tls-fixed-width-limb-arithmetic.md) with one full-limb wide product
and one multiply-accumulate operation. It specifies mathematics only; it adds
no implementation, tests, fixture, generated proof, field operation, or timing
claim.

The supported concrete widths for the initial contract are 4, 8, 32, and 64
bits. For a width `w`, let `B = 2^w`. Every input limb is a canonical unsigned
integer in `[0, B)`. Operands outside that range are invalid and must not be
silently truncated by a conforming concrete API. The abstract operations do
not select a package, ABI, storage layout, multiplication instruction, or
compiler strategy.

## Wide multiplication

For `a, b in [0, B)`, define `P = a * b`. Its exact wide result is the unique
pair `(lo, hi)` satisfying

```text
lo = P mod B
hi = floor(P / B)
P  = lo + B * hi
```

The range is `0 <= P <= (B - 1)^2`, `lo in [0, B)`, and `hi in [0, B - 2]`.
The high-limb bound is attained when `a = b = B - 1`, where
`(lo, hi) = (1, B - 2)`. The pair represents the full product in
little-endian limb order `(lo, hi)`; it is not a signed product or a CPU
high/low flag convention.

## Single multiply-accumulate

For `a, b, addend, carry_in in [0, B)`, define

```text
T = a * b + addend + carry_in
```

The operation returns `(lo, carry_out)` where

```text
lo        = T mod B
carry_out = floor(T / B)
T         = lo + B * carry_out
```

Both `carry_in` and `carry_out` are full unsigned limbs, not bits. The exact
maximum is

```text
T_max = (B - 1)^2 + 2(B - 1) = B^2 - 1
```

When all four inputs are `B - 1`, the output is exactly
`(lo, carry_out) = (B - 1, B - 1)`.

Therefore `0 <= T <= B^2 - 1`, `lo in [0, B)`, and `carry_out in [0, B)`.
In particular, `carry_out` may be greater than one. The operation consumes
exactly one product, one addend, and one full-limb incoming carry. It does not
define accumulation of two or more products or repeated accumulation without
an intervening specified operation.

For the concrete widths, the largest intermediate at `w=64` is `2^128 - 1`,
which fits exactly in an unsigned 128-bit integer. A concrete implementation
using `u128` can therefore represent this single operation without overflow
at every supported width. Any alternative intermediate representation must
state its range and semantics and preserve the exact equations above.

## Representation and boundaries

The output pair is little-endian: the low limb has weight `B^0`, and the high
or carry-out limb has weight `B^1`. For multiply-accumulate, reconstruction is
`a*b + addend + carry_in = lo + B*carry_out`. The full-limb carry is distinct
from F03a's one-bit add/sub carry and borrow. It must not be passed through a
bit-only API or treated as an unsigned CPU carry flag.

This contract does not define multi-limb multiplication, a product-sum API,
column accumulation bounds, prime-field multiplication or reduction, modular
folds, squaring, inversion, curve arithmetic, or serialization. In particular,
the radix-2^51 field carry/fold behavior in X25519 and Ed25519 remains a
different field-specific contract. F03d's finite add/sub model certificate
does not establish either operation specified here.

## Evidence and implementation boundaries

The follow-up evidence child should use an independent arbitrary-precision
integer oracle and an independently expressed multiply checker/reference,
such as shift-and-add or schoolbook multiplication, with pinned expected
values. At 4 bits, it can exhaustively
enumerate 256 wide products and 65,536 multiply-accumulate input tuples. At 8
bits, wide multiplication has 65,536 exhaustive input pairs; exhaustive
multiply-accumulate would require `2^32` input tuples, so that operation must
use 256 structured edge tuples (each of the four inputs from
`{0, 1, B - 2, B - 1}`) plus 4,096 deterministic seeded tuples with a
recorded seed. At 32 and 64 bits, use 256 boundary-rich and 4,096 seeded
deterministic samples per operation, record seeds and counts, and label them
as samples. Keep negative controls targeted: swap the observed low/high
limbs, omit the addend, and truncate a multi-bit incoming carry to one bit
while pinned expected values remain unchanged. These targets do not imply
that evidence already exists. The corpus should record exact generated counts
and input/output digests. Values above `2^53 - 1` must use a lossless portable
representation, such as decimal or hexadecimal strings with canonical
parsing; JSON numbers consumed by binary64-only implementations are not
lossless. For invalid-input controls, test each labeled argument separately
(both multiplicands, addend, and carry-in), using an out-of-domain value when
the input representation can express it. Keep these oracle controls distinct
from the F03e3 candidate replay controls.

F03e4 is deferred feasibility work after F03e3: compare two independently
expressed models and measure tractable certificate domains or structural
decompositions before selecting any model-proof scope. It must state source/WIR
linkage and timing boundaries. It does not gate finite candidate evidence in
F03e3 or planning for F04, and it makes no promise that an exhaustive wide
miter is feasible.

A later Rust implementation child should add only the two specified
single-limb public operations to the existing limb package, validate all
operands against the selected width, and replay the pinned oracle corpus.
Multi-product helpers and field algorithms require separate contracts and
review. Language, compiler, optimization, architecture, and timing assumptions
remain separate from the mathematical specification. No constant-time claim
follows from these equations or from functional tests.
