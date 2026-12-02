# TLS-F04i: Rust P-256 Square and Inverse Candidate

## Scope and dependency

This candidate implements the public operations defined by
[TLS-F04g](tls-p256-field-square-inverse.md), using the canonical
`P256FieldElement` representation from F04c and `mul` from F04f. It adds only
`square` and `inverse` plus the typed zero-input error. It does not add a
general exponentiation API, a different squaring algorithm, batch inversion,
point operations, scalar arithmetic, timing policy, or a secret-use claim.

The API is:

```rust
pub fn square(&self) -> Self
pub fn inverse(&self) -> Result<Self, P256InverseError>
```

`P256InverseError::ZeroFieldElement` is returned for zero. The error is
displayed as `zero_field_element`. `inverse` checks zero before doing field
operations. For each nonzero canonical value it evaluates the fixed public
exponent `p-2`, using exactly the 256-bit left-to-right recurrence in F04g:
start at one, square for each exponent bit from bit 255 to bit 0, then multiply
by the input when that bit is one. No input-dependent exponent, generic `pow`,
or alternate addition chain is exposed. The recurrence is functional
specification only; it implies no compiler, machine, latency, or side-channel
property.

`square(a)` is exactly `mul(a,a)`. Both methods return canonical elements and
preserve existing decoding and multiplication behavior. For a nonzero `a`,
the inverse must satisfy `mul(a, inverse(a)) == 1`.

## Candidate evidence

The implementation replay consumes all F04h pinned rows through public
operations: 13 square boundary rows, 13 inverse boundary rows including the
zero error row, and all 4,096 deterministic sample rows for both square and
inverse. It must reproduce the F04h ordered output counts and SHA-256 digests
exactly. The corresponding oracle runs as an independent preceding build step.
These are finite candidate replays, not exhaustive field evidence or a proof.

Normal fast tests exercise boundary rows and each candidate control. The full
4096-row candidate replay is a mandatory optimized test step in both package
BUILD wrappers, so coverage instrumentation need not multiply the cost of the
entire corpus. BUILD must not downsample, skip, or conditionally omit that
full replay. Coverage remains scoped to production `lib.rs` and must meet the
existing 90% floor with the normal tests. Record debug, release, and selected
coverage-mode replay durations as local feasibility observations only.

The three controls retain pinned expected results and send observed outputs
through the same comparators as positive candidate rows:

1. For input 2, replace square's observed result with 2 (identity path); the
   pinned expected square is 4, and the comparison must fail.
2. For input zero, replace the observed inverse error with a returned zero
   element; the pinned expected outcome is `zero_field_element`, and the
   comparison must fail.
3. For input 2, use exponent `p-3` in a test-only mutant; the pinned expected
   output is `(p+1)/2`, and the comparison must fail.

## Acceptance and non-claims

Acceptance requires the exact F04h boundary and sample counts/digests, typed
zero rejection, canonical output checks, inverse reconstruction for nonzero
inputs, all three observed-result mutation controls, Rust formatting, package
tests, Clippy, rustdoc, scoped coverage, both platform BUILD command lists,
and exact Go build-tool selector/cache registration for the F04h corpus.
No finite result here claims exhaustive correctness, formal proof,
constant-time behavior, performance security, point validity, ECDH, or TLS
conformance.
