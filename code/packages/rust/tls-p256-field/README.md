# tls-p256-field

This Rust package implements the repository-owned P-256 field contract for
canonical field-integer conversion and modular add/subtract. It depends on
`tls-limb-arithmetic` for checked one-limb carry and true-borrow operations.
See the [Rust API contract](../../../specs/tls-p256-field-add-sub-rust.md) and
[mathematical contract](../../../specs/tls-p256-field-add-sub.md).

The public type has a private four-`u64` little-endian representation and can
be constructed only by strict 32-byte big-endian decoding. It does not expose
raw limbs, scalars, points, multiplication, reduction, curve checks, ECDH, or
a timing claim.

## Evidence

Unix and Windows BUILD wrappers run the independent F04b Python oracle. The
Rust integration test replays its exact boundary families, overlap labels,
4096 SHA-256 counter samples, codecs, and pinned output digests through public
exports. Candidate-output mutation controls are separate from oracle
mutations. This is bounded functional evidence, not an exhaustive proof or a
constant-time claim.
