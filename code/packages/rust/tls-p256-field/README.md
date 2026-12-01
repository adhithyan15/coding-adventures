# tls-p256-field

This Rust package implements the repository-owned P-256 field contract for
canonical field-integer conversion and modular add/subtract/multiply. It
depends on `tls-limb-arithmetic` for checked carry/borrow and full-limb MAC
operations.
See the [add/sub Rust API contract](../../../specs/tls-p256-field-add-sub-rust.md),
the [multiply Rust API contract](../../../specs/tls-p256-field-mul-rust.md),
and the [mathematical contracts](../../../specs/tls-p256-field-add-sub.md) and
[multiply/reduction contract](../../../specs/tls-p256-field-mul.md).

The public type has a private four-`u64` little-endian representation and can
be constructed only by strict 32-byte big-endian decoding. Multiplication
uses a private eight-limb schoolbook product and fixed 512-bit reduction; no
raw product or reducer is exposed. The package does not provide scalars,
points, curve checks, ECDH, or a timing claim.

## Evidence

Unix and Windows BUILD wrappers run the independent F04b add/subtract and
F04e multiplication Python oracles. Rust tests replay their exact boundary
families, overlap labels, deterministic samples, and pinned digests through
public methods. F04f candidate-output mutation controls are separate from
F04e oracle mutations. This is bounded functional evidence, not an exhaustive
proof or a constant-time claim.
