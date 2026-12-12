# TLS-F04g: P-256 Field Squaring and Nonzero Inversion

## Status, sequence, and scope

This document adds the mathematical contracts for P-256 field squaring and
nonzero inversion after the F04f multiplication candidate. It depends on the
canonical domain in [TLS-F04a](tls-p256-field-add-sub.md) and the multiplication
operation in [TLS-F04d](tls-p256-field-mul.md). It is spec-only: no Rust code,
corpus, proof, implementation or timing result is added here.

The field is `Fp = {a in Z | 0 <= a < p}`, where
`p = 2^256 - 2^224 + 2^192 + 2^96 - 1` is the P-256 prime specified by
[NIST SP 800-186 §3.2.1.3](https://nvlpubs.nist.gov/nistpubs/SpecialPublications/NIST.SP.800-186.pdf).
This is field arithmetic only. It creates no scalar, point, curve-validation,
ECDH or TLS key-share contract, and makes no claim of suitability for
secret-dependent cryptographic use.

## Square contract

Squaring accepts every canonical `a in Fp`, including zero, and is defined
solely by the already specified multiplication:

```text
square_p(a) = mul_p(a, a)
```

The result is canonical and satisfies `0 <= square_p(a) < p` and
`square_p(a) = a^2 mod p`. No separate squaring algorithm, raw wide-product
result, generic exponentiation API, or multiply-square tuning choice is part
of this contract. In particular, `square_p(0)=0`, `square_p(1)=1`, and
`square_p(p-1)=1`.

## Inverse contract

Inversion accepts only the nonzero domain

```text
Fp* = {a in Z | 1 <= a < p}
```

For each accepted `a`, `invert_p(a)` returns the unique canonical `x in Fp`
such that `mul_p(a,x)=1`. Zero is rejected with the semantic error category
`zero_field_element`; it does not panic, return a field value, or silently
substitute a value. Decoding and canonical-element admission remain the
F04a/F04c boundary; this contract does not introduce a raw integer input.

Since `p` is prime, Fermat's little theorem gives `a^(p-1) = 1 mod p` for
every `a in Fp*`. Therefore

```text
invert_p(a) = a^(p-2) mod p
p-2 = 0xffffffff00000001000000000000000000000000fffffffffffffffffffffffd
```

The exponent is exactly 256 bits and has 128 set bits. Existence follows
because `a * a^(p-2) = a^(p-1) = 1 mod p`. For uniqueness, if `a*x = 1` and
`a*y = 1`, then `a*(x-y)=0`; because `a` is nonzero in the prime field, this
implies `x=y mod p`. The canonical range chooses the unique representative.

Useful boundary consequences are `invert_p(1)=1`,
`invert_p(p-1)=p-1`, and `invert_p(2)=(p+1)/2`. `invert_p(0)` has no field
result and must report `zero_field_element`.

## Bounded exponent-bit reference

The reference is a fixed 256-bit left-to-right exponent recurrence for the
fixed public constant `p-2`, expressed only in terms of `mul_p`. Let `b_i` be
bit `i` of `p-2`, and initialize `x=1`. For `i=255,254,...,0`, update

```text
x = square_p(x)
if b_i = 1: x = mul_p(x, a)
```

After consuming the first `m` exponent bits, `x` is the canonical residue of
`a` raised to the integer represented by that prefix. Appending bit `b_i`
updates the prefix exponent from `v` to `2v+b_i`, exactly matching the square
and optional multiply recurrence. After all 256 bits, the result is
`a^(p-2) mod p`, hence the unique inverse for `a in Fp*`.

This reference uses 256 square steps and 128 conditional multiply steps for
the pinned exponent. The loop count and exponent are mathematical bounds only.
They establish no constant-time, constant-work at machine level, compiler,
ISA, resource, latency, or side-channel property. Any implementation tuning,
addition-chain comparison, performance study, or timing work needs its own
scope and evidence after the bounded functional candidates.

## F04h verification plan and bounded evidence proposal

The independent F04h oracle should compute square expectations with arbitrary
precision `divmod(a*a,p)` and inversion expectations with a standard-library
arbitrary-precision modular exponentiation, then independently check canonical
range and reconstruction. For every nonzero inversion case, check
`(a*x) mod p = 1`. Cross-check inverse outputs with a separately written
fixed 256-bit exponent recurrence; do not use the candidate or its helper
functions to derive expected values. Zero is checked against the semantic
error category, not by applying the exponent expression to it.

Reuse the F04a named values
`E={0,1,2,p-2,p-1}` and
`L={0,1,2^64-1,2^64,2^128-1,2^128,2^192-1,2^192,2^224-1,2^224,p-2,p-1}`.
For square, these form 17 labeled family memberships and 13 distinct input
values (the four shared values are `0,1,p-2,p-1`). For inversion, include
the 15 nonzero family memberships and 12 distinct nonzero values, plus the
single zero-rejection case. Preserve both family labels where a value is in
both sets; do not report family membership count as distinct case count.

Also pin 4,096 deterministic nonzero sample values, `i=0..4095`, one value
per index, from domain
`coding-adventures/TLS-F04h/P256-square-invert/v1`. Derive each from
SHA-256 of the UTF-8 domain, one zero octet, `u32_be(i)`, `u8(0)`, and
`u32_be(k)` in that order. Interpret the 32-byte digest as an unsigned
big-endian integer. Accept only digest integers in `[1,p)`; retry `k`
from `0` through `2^32-1` inclusive, and stop with an explicit exhaustion
failure rather than wrapping. Use the same 4,096 inputs for square and
inversion. Pin generator version, input/output counts, ordered row digests,
and error rows. These are bounded oracle and candidate-replay receipts, not
an exhaustive proof.

Pin future candidate controls to at least these witnesses, with canonical
32-byte big-endian outputs:

- `square_p(2)=4` (hex `0000000000000000000000000000000000000000000000000000000000000004`)
  detects an accidental identity/`mul_p(a,1)` square path.
- `invert_p(0)` must return `zero_field_element`; returning zero from raw
  exponentiation is a distinct, rejected behavior.
- `invert_p(2)=(p+1)/2` (hex
  `7fffffff80000000800000000000000000000000800000000000000000000000`)
  distinguishes the required `p-2` exponent from `p-3`, whose result is
  `3fffffffc0000000400000000000000000000000400000000000000000000000`, and
  from returning the input unchanged.
- `square_p(p-1)=1` and `invert_p(p-1)=p-1` cover the canonical upper edge.

Keep oracle checks separate from later candidate-output mutation checks.
F04g/F04h/F04i do not claim exhaustive 256-bit correctness, a proof, timing
behavior, point validity, curve correctness, ECDH, or TLS conformance.

## Explicit non-goals

- A public `pow`, general exponent, batch inversion, or generic field API.
- Scalar/order-`n` arithmetic; point or curve operations; ECDH or TLS routes;
  X25519 or cross-group dispatch/representation.
- Optimized squaring, addition-chain selection, performance benchmarking,
  constant-time analysis, side-channel testing, or secret-use approval.
