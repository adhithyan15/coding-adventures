# TLS Fixed-Width Limb Add and Subtract

## Status and scope

This is the normative mathematical contract for the first fixed-width arithmetic
leaf in the repository-owned TLS foundations path (TLS-F03a). It defines one
unsigned limb addition with carry-in and one unsigned limb subtraction with
borrow-in. It is a specification only: it adds no implementation, tests,
fixtures, proof certificate, package API, constant-time claim, or TLS
conformance claim.

The operation is parameterized by a positive limb width `w`. Let
`B = 2^w`. Each operand limb is an unsigned integer in `[0, B)`, and each
incoming carry or borrow is a bit in `{0, 1}`. The result is one limb in
`[0, B)` and one outgoing bit in `{0, 1}`. A later consumer may chain these
operations over a fixed number `n >= 1` of limbs.

This contract does not select a production width, language, ABI, memory layout,
maximum limb count, timing guarantee, or implementation strategy. A concrete
implementation must separately declare its supported widths, representation,
input validation behavior, compiler/toolchain/target assumptions, and security
boundary before claiming conformance. Inputs outside the stated mathematical
domain are not silently truncated by this specification.

## Single-limb operations

For addition, given `a, b in [0, B)` and `c_in in {0, 1}`, define the integer
`T = a + b + c_in`. The exact output is the unique pair `(s, c_out)` satisfying

```
s     = T mod B
c_out = floor(T / B)
T     = s + B * c_out
```

The input bounds imply `0 <= T <= 2B - 1`, `s in [0, B)`, and
`c_out in {0, 1}`.

For subtraction, given `a, b in [0, B)` and `b_in in {0, 1}`, define the
signed integer `D = a - b - b_in`. The exact output is the unique pair
`(d, b_out)` satisfying

```
d     = D mod B                 # least nonnegative residue
b_out = 1 if D < 0 else 0
D     = d - B * b_out
```

The input bounds imply `-B <= D <= B - 1`, `d in [0, B)`, and
`b_out in {0, 1}`. In particular, `D = -B` is valid and produces
`d = 0, b_out = 1`. The outgoing borrow is set precisely when the unsigned
minuend is smaller than the subtrahend plus incoming borrow. It reports an
actual borrow; a caller that needs `no_borrow` computes `no_borrow = 1 - b_out`.

The accepted carry-in and borrow-in are exactly bits. This contract does not
specify a general integer API that coerces, masks, or saturates invalid inputs.

## Chaining and representation

For `n` limbs, the canonical abstract representation is a little-endian tuple
`(x_0, ..., x_(n-1))`, where each `x_i in [0, B)`, denoting

```
value(x) = sum(x_i * B^i for i = 0 .. n-1)
```

A concrete API may choose a different storage layout only if its adapter
preserves this limb order and the equations below. For each addition column,
start with `c_0 in {0,1}` and compute

```
(s_i, c_(i+1)) = add_limb(a_i, b_i, c_i)
```

for `i` increasing from zero. Every intermediate carry remains a bit. With
`A = value(a)`, `C = value(b)`, and `S = value(s)`, the full recurrence obeys

```
A + C + c_0 = S + c_n * B^n
```

For subtraction, start with `q_0 in {0,1}` and write the incoming borrow
as `q_i` to distinguish it from operand `b`:

```
(d_i, q_(i+1)) = sub_limb(a_i, b_i, q_i)
```

Every `q_i` is a bit, and for `A = value(a)`, `C = value(b)`, `D = value(d)`:

```
A - C - q_0 = D - q_n * B^n
```

These identities follow by multiplying each column equation by `B^i` and
summing: adjacent `carry_i * B^i` or `borrow_i * B^i` terms cancel, leaving
only the initial and final bit terms. Thus the low `n` output limbs are the
residue modulo `B^n`; the final carry or borrow records the one-bit
quotient/sign extension at that fixed boundary.
No extra limb is part of the `n`-limb result unless a separately specified
adapter explicitly returns the final bit as metadata.

## Flags and neighboring contracts

This primitive publishes unsigned carry-out for addition and borrow-out for
subtraction. It does not publish signed overflow, zero, negative, saturation,
CPU status flags, or a combined ALU result. A consumer that needs a
no-borrow convention must compute `1 - borrow_out` explicitly and document
that mapping.

[AR01](AR01-arithmetic-contract.md) (`arithmetic`) already specifies a
gate-level ALU whose subtraction carry means **no borrow** (`a >= b`),
following its stated ARM-style convention; this specification's subtraction
output is the positive borrow bit. AR01's ALU is a separate layer and is not
redefined here. Its bit-vector circuit is not this word-limb primitive.

[`bignum-core`](../packages/rust/bignum-core/README.md) already provides
normalized arbitrary-precision signed integers with variable-length base-2^32
magnitude limbs. Its add/subtract operations manage magnitude length and sign;
they do not constitute this fixed-width public contract. Reusing its integer
arithmetic as an independent oracle is allowed only if the expected results
are derived outside the implementation under test and the dependency and
independence are disclosed.

The existing [Rust X25519](../packages/rust/x25519/src/lib.rs) and
[Ed25519](../packages/rust/ed25519/src/lib.rs) field code uses five radix-2^51
limbs inside arithmetic modulo `2^255 - 19`. Its propagation step shifts by
51 bits and can fold a top carry back into limb zero multiplied by 19. That
carry is a radix-field quotient/fold value, not this contract's one-bit carry
between base-`2^w` limbs; field limbs may also be temporarily wider than 51
bits.
Those implementations are useful inventory and future consumers, not evidence
that this specification is already implemented or proved. No field reduction,
modular add/subtract, multiplication, curve algorithm, or field-element
canonicalization belongs here.

## Evidence targets for a later child

These are proposed initial evidence targets for separate TLS-F03b oracle
validation and TLS-F03c candidate replay; this specification itself does not
generate evidence. The first oracle-validation artifact is documented in the
[versioned F03b fixture](data/tls-fixed-width-limb-arithmetic/README.md). It
validates the integer model independently of a candidate and does not claim
candidate conformance. For each width, deterministically enumerate all `a`,
`b`, and incoming-bit values for each operation:

| Width `w` | Add cases (`2^w * 2^w * 2`) | Subtract cases (`2^w * 2^w * 2`) | Both operations |
|---:|---:|---:|---:|
| 4 | 512 | 512 | 1,024 |
| 8 | 131,072 | 131,072 | 262,144 |

The enumerator may be represented by a compact deterministic domain
specification and generator rather than a committed JSON row for every tuple.
Record the domain/version, per-operation generated count, generator and oracle
revisions or digests, and run result so the exact finite domain can be replayed.
The table gives per-operation counts: 512 additions and 512 subtractions at
4-bit; 131,072 of each at 8-bit. The combined count is the sum of both
operations for that width.

The independent integer oracle should use unbounded signed integers and the
mathematical definitions above, not the candidate's limb recurrence. It must
derive expected output limbs and the final bit from `T`, `D`, and modulus
`B^n`; it must not call the candidate or copy its carry/borrow helper. F03b may
validate the oracle against independent model calculations, hand-derived edge
vectors, and the stated range/reconstruction invariants before a candidate
exists; report this as **oracle validation**, not candidate conformance. F03c
replays the deterministic 4/8-bit domains through the selected implementation
and compares its outputs with the pinned oracle. For 32- and 64-bit limbs,
target boundary-rich and seeded random differential cases, record the seed and
case count, and do not label sampling as exhaustive.

Evidence-checker controls should reject/classify as outside-domain each limb
equal to `B` and incoming values `-1` and `2`. Mutate observed add carry,
subtract borrow, output limb, and limb order while keeping expected oracle
outputs pinned; each mutation must fail at its intended assertion. Apply oracle
validation mutations in F03b and candidate-replay mutations in F03c. These
controls establish checker sensitivity for those mutations, not general fault
detection.

An independently kernel-checked arithmetic proof is optional future evidence.
If pursued, report the exact statements, representation assumptions, kernel,
checker inputs, generated certificate, and checked revision. This specification
makes no proof claim and does not treat a prose derivation or test corpus as a
proof certificate.

## Timing and implementation assumptions are separate

The equations specify functional behavior only. They make no constant-time or
constant-work claim. A language/target implementation must separately state
which inputs can be secret, its supported compiler and optimization settings,
architecture/ISA assumptions, and what timing evidence was gathered. Source
inspection alone cannot establish resistance to compiler transformations or
hardware side channels. A fixed iteration count, branchless source, exhaustive
functional tests, or an optional arithmetic proof does not by itself establish
constant-time execution.

The first implementation may be generic over `w` mathematically. A concrete
implementation may use intentional machine wrapping when it preserves the
specified limb and flag results. It must state the range and semantics of every
widened intermediate and prove that the selected operations recover the
specified output bits; it must not rely on accidental overflow or an
unspecified host-language behavior. A wider multiply is not implied by these
add/sub contracts. Any future multiplication or multiply-accumulate work needs a
separate prerequisite/spec that states its exact intermediate-width bounds and
carry range before field arithmetic relies on it.

## Non-goals

This contract does not provide general multiprecision integers, variable-length
normalization, signed-magnitude arithmetic, comparisons, shifts, multiplication,
division, modular reduction, prime-field operations, byte encoding, curve
operations, CPU flags, or a constant-time guarantee. It does not establish
TLS support, cryptographic security, or correctness of existing X25519,
Ed25519, or gate-model packages.
