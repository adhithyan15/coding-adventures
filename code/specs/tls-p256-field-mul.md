# TLS-F04d: P-256 Canonical Field Multiplication

## Status and scope

This document specifies a reference mathematical contract for multiplying
canonical P-256 field elements. It is a spec-only child of
[TLS-F04a](tls-p256-field-add-sub.md); it adds no implementation, fixture,
proof, performance, or timing claim. The intended later candidate is a
P-256-specific extension of the canonical four-little-endian-`u64` adapter.

The contract is only `mul_p(a,b) = (a*b) mod p`, for `a,b` in `[0,p)`, with
one canonical output in `[0,p)`. It does not expose raw product or reduction
operations, accept noncanonical integers, define scalar arithmetic, or imply
that a coordinate is a valid point. Squaring, inversion, point arithmetic,
ECDH, TLS key-share execution, optimized algorithms, and timing properties
are out of scope.

The modulus and TLS coordinate context are those in
[NIST SP 800-186 §3.2.1.3](https://nvlpubs.nist.gov/nistpubs/SpecialPublications/NIST.SP.800.186.pdf)
and [RFC 9846 §4.3.8.2](https://www.rfc-editor.org/rfc/rfc9846.html#section-4.3.8.2) and [§9.1](https://www.rfc-editor.org/rfc/rfc9846.html#section-9.1).
Let `p = 2^256 - 2^224 + 2^192 + 2^96 - 1`, `B=2^64`, and `R=B^4=2^256`.
The four-limb adapter represents `x = Σ x_i B^i`, with each `x_i` in
`[0,B)`; a field element additionally requires `x<p`. This mathematical
representation creates no Rust layout or ABI promise.

## Reference wide product

The reference product is the ordinary four-by-four schoolbook product, with
four rows and four multiply-accumulate cells per row, using the full-limb MAC relation in [TLS-F03e1](tls-fixed-width-limb-multiply.md).
The later candidate may reuse the F03e3 Rust operation, but this mathematical
contract does not depend on that implementation. Store the eight-limb result
in `t[0]` through `t[7]`, initialized to zero. For row index `i` with
`0 <= i < 4`, start `carry=0`; for each cell index `j` with `0 <= j < 4`, set
`S=a_i*b_j+t[i+j]+carry`, then set `t[i+j]=S mod B` and
`carry=floor(S/B)`. The one-limb bound is
`S <= (B-1)^2 + 2(B-1) = B^2-1`, hence both outputs fit one limb.

At the start of row `i`, the exact prefix invariant is
`Σ t[k]B^k = b*Σ_{h<i} a_h B^h`; untouched higher limbs are zero. After
processing the first `m` cells, where `0 <= m <= 4` and cell indices satisfy
`0 <= j < m`, the exact prefix invariant is
`Σ t[k]B^k + carry*B^(i+m) = b*Σ_{h<i} a_h B^h +
a_i*Σ_{j<m} b_j B^(i+j)`. After four cells, the carry term is assigned to
`t[i+4]`, and the row sum has been incorporated exactly:
`Σ t[k]B^k = b*Σ_{h<=i} a_h B^h`. In particular, `t[i+4]` is zero at row
start: the preceding row can touch no limb beyond `i+3`; the current row
assigns its final carry to this previously zero cell. No carry is silently
discarded. After row 3, `T=Σ_{k=0}^7 t[k]B^k=a*b`. Since both operands are
less than `R`, `T<R^2` and eight limbs suffice.

## Canonical remainder reference recurrence

Scan the 512 bits `e` of `T` from most significant to least significant,
starting with `r=0`. For each bit, form `u=2r+e`; set `q=1` iff `u>=p`, else
`q=0`; then set `r=u-q*p`. Before every step `0<=r<p`, so
`0<=u<=2p-1<2R`: `u` needs at most 257 bits (five limbs, with only the top
bit of the fifth limb possibly set). The recurrence must preserve and use
that top bit in comparison and subtraction. Because `u<2p`, `q` is exactly
the quotient `floor(u/p)` and is either zero or one; the subtraction is
therefore exact Euclidean division, yielding `u=q*p+r` with `0<=r<p`.

After consuming `m` bits, the invariant is that `r` equals the integer
represented by the consumed bit prefix modulo `p`. Appending bit `e` changes
that prefix from `v` to `2v+e`; the recurrence computes
`(2v+e) mod p`. After all 512 bits, `r=T mod p`. Thus the full contract is
`a*b = Q*p+r` for an integer `Q` and unique `r` in `[0,p)`.

This fixed-count recurrence is a reference specification, not a required
implementation strategy or a constant-time claim. Barrett and Montgomery
are deferred: they introduce additional quotient bounds or a distinct
Montgomery representation and conversion contract. No optimized path is
specified here.

## Independent oracle and bounded evidence

The future F04e oracle should use a standard-library arbitrary-precision
integer calculation `divmod(a*b,p)`, then independently check reconstruction
`a*b=Q*p+r` and `0<=r<p`. Cross-check with a separately written double-and-add
modular multiplication, not the same product/remainder helper. Pin the input
families, expected outputs, generator version, and corpus digests. Reuse the
F04a edge and limb-boundary input families and sample 4,096 deterministic
pairs with `i=0..4095`, `j=0,1` in order. Use domain
`coding-adventures/TLS-F04e/P256-mul/v1`; for each pair, derive each operand
with SHA-256 over the domain, zero octet, `u32_be(i)`, `u8(j)`, and retry
`u32_be(k)`, with `k=0..2^32-1`. Reject digest integers `>=p`; if retries
are exhausted, stop and fail generation without wrapping. Preserve family
labels and count duplicate overlap explicitly. Include anchors `0*x=0`,
`1*x=x`, and `(p-1)^2 mod p=1`. F04e is finite oracle evidence, not an
exhaustive proof or candidate replay.

Pin negative controls to these witnesses:

- Dropping the high product limb: `a=p-1,b=2` gives `T=2p-2>R`; the expected
  output is `p-2`, while reducing only the low 256 bits gives
  `R-2(R-p)-2`, a different canonical residue.
- Losing the reducer's 257th bit: for the same product, the final recurrence
  step has `u=2p-2`; its low 256 bits alone are below `p`, so omitting the
  top bit changes the output from `p-2` to `R-2(R-p)-2`.
- Omitting a conditional subtraction: `a=b=p-1` yields `T=(p-1)^2`; the
  final step has prior `r=(p+1)/2`, bit `e=0`, and `u=p+1`, so the required
  output is `1`, not `p+1`.
- Truncating MAC carry to one bit: with `a=b=p-1`, the first cell has
  `a_0=b_0=B-2`, sum `(B-2)^2`, and carry `B-4`; the expected final result
  is `1`. Pin a mutant replay that changes this carry and demonstrate the
  resulting mismatch.
- Replacing `>=` with `>`: use an internal valid-state reducer-step witness
  `r=(p-1)/2,e=1`, which gives `u=p`; the required result is zero and the
  mutant leaves `p`. This is an internal step witness, not a claim that this
  state occurs in a nonzero canonical product's bit-prefix sequence.

Keep oracle mutations separate from candidate-output mutations. None of
these finite controls establishes timing behavior, source-level proof, or
cryptographic suitability.
