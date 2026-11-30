# TLS-F04a: P-256 Field Elements and Modular Add/Subtract

## Status and scope

This document specifies a repository-owned mathematical contract for one
prime field: the field used by the NIST P-256 curve, also named `secp256r1` in
TLS. It covers canonical field-element representation, strict conversion
between canonical elements and 32-byte big-endian field integers, and modular
addition and subtraction. It is a spec-only milestone. It adds no code,
fixture corpus, test result, generated proof, or timing claim.

This is the first child of the TLS-F04 field-arithmetic parent. It does not
specify multiplication or reduction, squaring, inversion, scalar arithmetic,
curve points, or ECDH. In particular, a valid field element is not thereby a
valid P-256 coordinate or point. It does not make the TLS `secp256r1` group
executable or claim TLS conformance.

## Normative references and parameters

- [RFC 9846, Section 9.1](https://www.rfc-editor.org/rfc/rfc9846.html#section-9.1)
  identifies `secp256r1` as a mandatory-to-implement group, subject to the
  application-profile qualification in that section.
- [RFC 9846, Section 4.3.8.2](https://www.rfc-editor.org/rfc/rfc9846.html#section-4.3.8.2)
  defines ECDHE key-share encoding for `secp256r1`: the uncompressed-point
  representation contains 32-byte `X` and `Y` coordinates in network byte
  order, left-padded with zero octets when needed. This spec defines only the
  field-integer conversion used for one coordinate; it does not decode or
  validate the complete point representation.
- [NIST SP 800-186, Section 3.2.1.3](https://nvlpubs.nist.gov/nistpubs/SpecialPublications/NIST.SP.800-186.pdf)
  defines the P-256 domain parameters, including its field prime.
- [TLS fixed-width limb add/subtract](tls-fixed-width-limb-arithmetic.md)
  (TLS-F03a) supplies the one-limb equations; its Rust candidate is TLS-F03c.

The field modulus is

```text
p = 2^256 - 2^224 + 2^192 + 2^96 - 1
  = 0xffffffff00000001000000000000000000000000ffffffffffffffffffffffff
```

This `p` is the coordinate field modulus. It is distinct from the P-256
subgroup order `n`, which bounds scalars. This contract defines no scalar
representation or scalar conversion.

## Canonical field-element domain and adapter representation

The abstract field-element domain is

```text
Fp = { x in Z | 0 <= x < p }
```

Every field element has exactly one canonical integer value in that range.
The adapter representation for this contract is a four-element array of
unsigned 64-bit limbs in little-endian limb order:

```text
x = limb[0]
  + limb[1] * 2^64
  + limb[2] * 2^128
  + limb[3] * 2^192
```

Each limb is a `u64`; the array therefore represents one integer in
`[0, 2^256)`. It represents a field element only when that integer is less
than `p`. The array order is an abstract adapter convention for independently
checking the math. It does not promise a Rust struct layout, ABI, public
package type, or byte serialization.

The field-element abstraction admits only canonical values. Operations do not
accept a second representation of the same residue, and no implicit reduction
is performed when constructing an element from a raw integer or byte string.

## Strict field-integer conversion

### Decode

Decode accepts exactly 32 octets. Interpret them as one unsigned big-endian
integer `x`. If the input length is not exactly 32, decoding fails with the
semantic category `wrong_length`. Otherwise, if `x >= p`, decoding fails with
the semantic category `noncanonical_field_integer`. If `0 <= x < p`, the
result is the unique field element with value `x`.

Length validation precedes integer-range validation. The semantic error
categories retain no input bytes or integer value. An implementation may
choose concrete error type names separately, but it must preserve these
distinctions and this precedence.

### Encode

Encoding accepts one canonical field element and returns exactly 32 octets:
its unsigned big-endian integer representation, left-padded with zero octets
to 32 bytes. Encoding cannot fail for a value in `Fp`. It does not emit a
SEC1 point prefix or a scalar encoding.

This conversion is compatible with the coordinate byte strings used inside
the RFC 9846 `secp256r1` uncompressed-point format. It is not a point decoder:
the prefix, coordinate pairing, curve equation, and public-key checks belong
to a later point/key-share contract. A canonical coordinate integer alone
only establishes that one integer is in `[0,p)`; it establishes no curve
equation or point validity.

## Modular addition

For `a, b in Fp`, define

```text
s = a + b
q = 1 if s >= p, otherwise 0
r = s - q*p
```

The operation returns the unique canonical field element `r`, so
`0 <= r < p` and `a + b = r + q*p`. Since `0 <= s <= 2p - 2`, `q` is always
either zero or one; no repeated correction is needed in the mathematical
contract.

The four-limb representation uses radix `R = 2^256`. Its raw limb addition
may produce a carry `c` satisfying

```text
a + b = s_low + c*R,   0 <= s_low < R,   c in {0, 1}
```

That radix carry is part of the integer value used to decide the field
correction. It is not interchangeable with `q`, and it must not be discarded
before establishing whether the full sum is at least `p`. The required
observable result remains the exact `r` in `a + b = r + q*p`; this spec does
not prescribe a machine-level correction sequence.

Boundary consequences include `(p - 1) + 1 = 0` and
`(p - 1) + (p - 1) = p - 2`. The second case crosses the `2^256` radix
boundary before reduction, so a checker must account for the top carry.

## Modular subtraction

For `a, b in Fp`, define

```text
q = 1 if a < b, otherwise 0
r = a - b + q*p
```

The operation returns the unique canonical field element `r`, with
`0 <= r < p`, and the exact identity

```text
a - b = r - q*p
```

Here `q` is the mathematical borrow indicator. For the raw four-limb
subtraction, let `d` be its low 256-bit result and `borrow` be one exactly
when `a < b`. Then

```text
a - b = d - borrow*R
```

When `borrow` is one, the low 256 bits of `d + p` equal the required field
result and the 257-bit addition has a carry of one; that carry records the
wrap at `R` and is not the field result. Equivalently, the canonical output
must satisfy `a - b = r - borrow*p`. An implementation must preserve the
borrow meaning and produce that identity; it must not confuse actual borrow
with a CPU no-borrow flag.

Boundary consequences include `0 - 1 = p - 1` and `1 - 2 = p - 1`.

## Validation and error boundary

Addition and subtraction operate only on values already admitted to `Fp` and
always return a value in `Fp`; they have no invalid-element case. Strict byte
decoding has only the `wrong_length` and `noncanonical_field_integer`
semantic failures defined above. No operation silently truncates or reduces
a raw input into the field.

The contract defines mathematical results, not constant-time behavior.
Neither these equations nor a later finite fixture pass establish timing,
compiler-output, or target properties. A concrete implementation's
cryptographic suitability requires separate review before secret-dependent
use. No side-channel test or claim is part of this milestone.

## Bounded evidence plan for the next children

The next evidence child should validate an independent oracle before a Rust
candidate exists. The future candidate child should replay the same pinned
corpus against the public API. These are separate receipts; an oracle check is
not candidate evidence, and candidate replay is not a proof over the 256-bit
domain.

Use canonical 32-byte hexadecimal strings for corpus operands and expected
outputs so values are lossless across languages. For each of add and subtract,
include two named Cartesian case families:

- semantic edges `E x E`, where `E = {0, 1, 2, p-2, p-1}`: 25 ordered
  operand pairs;
- limb/modulus boundaries `L x L`, where `L = {0, 1, 2^64-1, 2^64,
  2^128-1, 2^128, 2^192-1, 2^192, 2^224-1, 2^224, p-2, p-1}`: all 144
  ordered operand pairs.

The intersection of `E` and `L` is `{0, 1, p-2, p-1}`, so the two pair
families overlap on exactly 16 ordered pairs per operation. Preserve both
family labels on overlapping vectors. Count 169 family memberships and 153
distinct arithmetic operand pairs per operation; if a corpus keeps duplicate
records instead of merging labels, report 169 records per operation.
Explicit semantic anchors such as `p-1 + 1`, `1 + (p-1)`,
`(p-1) + (p-1)`, `0 - 1`, `1 - 2`, and `p-1 - 0` are members of these
families and should be tagged, not silently counted as new distinct pairs.
Carry propagation across each limb boundary is covered by
`(2^(64k)-1, 1)` for addition and `(2^(64k), 1)` for subtraction, for
`k = 1, 2, 3`; these are also members of `L x L`.

Also include successful decode and encode cases for `0`, `1`, and `p-1`
(three cases for each conversion, with leading zero octets preserved), plus
six decode rejection cases: `p`, `p+1`, `2^256-1`, and input lengths `0`,
`31`, and `33`. Report these 12 conversion cases separately from the
arithmetic pair counts.

Add 4,096 deterministic sampled operand pairs, with `i` taking every integer
from 0 through 4095 inclusive and `j = 0, 1` (processed in that order for
each `i`). The proposed generator is SHA-256 counter expansion with domain
string
`coding-adventures/TLS-F04a/P256-add-sub/v1`. For each `(i,j)`, initialize
retry index `k = 0`; hash the UTF-8 domain string, one zero octet,
`u32_be(i)`, `u8(j)`, and `u32_be(k)` in that order. Interpret the 32-byte
digest as a big-endian integer; accept it only when it is less than `p`,
otherwise try the next `k`. The retry index `k` may take every integer from 0
through `2^32-1` inclusive; if every retry value is rejected, fail generation
and report exhaustion. Never wrap `k` or reuse a prior counter. The evidence
child must pin the generator version, exact sample count, and input/output
digests. These samples are
finite sampled evidence, not exhaustive coverage.

Derive expected results with a standard-library arbitrary-precision Python
oracle. Validate the oracle separately using the reconstruction identities
above, the output range `0 <= r < p`, and a separately expressed conditional
correction checker that does not use the oracle's `% p` expression. There are
no published P-256 modular add/sub known-answer vectors claimed by this
contract; the generated fixture provenance must say so and point to the
normative parameter source instead of presenting generated values as
standardized vectors.

Targeted negative controls should detect: wrong-endian conversion, dropped
leading zero octets, acceptance of `p` or larger during decode, rejection of
`p-1`, discarded top carry before modular-add correction, use of `>` instead
of `>=` at the correction boundary, missing subtraction correction, and
reversed borrow/no-borrow interpretation. Keep oracle controls and candidate
output mutation controls separately named and reported.

## Explicit non-goals

- P-256 scalar/order-`n` representation or conversion.
- SEC1 point encoding/decoding, curve-equation checks, subgroup checks, point
  addition, scalar multiplication, ECDH, or TLS key-share execution.
- Prime-field multiplication/reduction, squaring, inversion, or a generic
  multi-prime field abstraction.
- Constant-time, side-channel, compiler, ISA, platform, or performance claims.
- TLS endpoint compliance or a claim that a TLS `secp256r1` route is
  cryptographically implemented.
