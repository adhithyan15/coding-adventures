# TLS-F04c: Rust P-256 Canonical Field API

## Status and scope

This document binds the mathematical contract in
[TLS-F04a](tls-p256-field-add-sub.md) to a small Rust candidate package at
`code/packages/rust/tls-p256-field`. The package depends on the existing
`tls-limb-arithmetic` crate for checked 64-bit carry and true-borrow helpers;
the existing limb package remains field-agnostic. F04c adds only strict
32-byte big-endian conversion and canonical modular addition and subtraction.
It does not define multiplication or reduction, scalar or point
operations, curve validation, ECDH, TLS key-share behavior, a timing claim,
or suitability for secret-dependent use.

The independent fixture and oracle are
[`tls-p256-field-add-sub`](data/tls-p256-field-add-sub/README.md). The package
must run the stand-alone F04b Python oracle from both Unix `BUILD` and
`BUILD_windows`, then replay its exact pinned boundary, deterministic-sample,
and codec receipts through the Rust public API. This is finite candidate
evidence, not a proof over all field elements.

## Public API

The `tls-p256-field` crate exposes these root-level names:

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct P256FieldElement { /* private canonical limbs */ }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum P256DecodeError {
    WrongLength,
    NoncanonicalFieldInteger,
}

impl P256FieldElement {
    pub fn from_bytes(input: &[u8]) -> Result<Self, P256DecodeError>;
    pub fn to_bytes(&self) -> [u8; 32];
    pub fn add(&self, rhs: &Self) -> Self;
    pub fn sub(&self, rhs: &Self) -> Self;
}
```

The four private limbs are little-endian `u64`s and represent an integer in
`[0,p)`. The only constructor accepts exactly 32 bytes, decodes big-endian,
and rejects values greater than or equal to `p`; there is no raw-limb
constructor, implicit reduction, or public layout/ABI promise. It checks byte
length before canonical range, returning `WrongLength` for lengths other than
32 and `NoncanonicalFieldInteger` for 32-byte values at least `p`. Errors
retain no input bytes or value. Encoding returns exactly 32 big-endian bytes
with leading zero octets preserved.

`add` and `sub` accept only values made by the canonical decoder and return
canonical values. They use the existing checked `add_with_carry` and
`sub_with_borrow` helpers at width 64. Addition must preserve the 257th sum
bit (the carry beyond limb 3) when deciding whether to subtract `p`.
Subtraction must preserve the true borrow bit when adding `p` back; the
correction sum's 257th bit is one for the borrow case and is not an output
field limb. Both operations obey the
identities and output range in F04a. They do not panic for legal field values.

## Candidate replay boundary

The Rust integration test replays the F04b ordered case families, labels,
coverage tags, SHA-256 counter stream, and codec records. It checks the
candidate's result rows against the fixture's pinned F04b digests; it does not
derive expected results from the candidate. Candidate-output mutations are
separate from the eight oracle mutations in F04b and use their pinned codec
and arithmetic witnesses. Go build-tool routing registers only the exact
F04b `cases.json` and `oracle.py` files for `rust/tls-p256-field`; the
fallback cache identity includes both paths so edits invalidate that
candidate's cache.

No source proof, exhaustive 256-bit claim, constant-time behavior, compiler or
platform claim, or TLS endpoint conformance follows from these checks.
