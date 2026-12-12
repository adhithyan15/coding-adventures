# tls-p256-field

This Rust package implements the repository-owned P-256 field contract for
canonical field-integer conversion and modular add/subtract/multiply/square
and nonzero inversion. It depends on `tls-limb-arithmetic` for checked
carry/borrow and full-limb MAC operations.

See the [add/sub Rust API contract](../../../specs/tls-p256-field-add-sub-rust.md),
[multiply Rust API contract](../../../specs/tls-p256-field-mul-rust.md),
[square/inverse Rust API contract](../../../specs/tls-p256-field-square-inverse-rust.md),
[add/sub mathematical contract](../../../specs/tls-p256-field-add-sub.md),
[multiply/reduction contract](../../../specs/tls-p256-field-mul.md), and
[square/inverse contract](../../../specs/tls-p256-field-square-inverse.md).

The public type has a private four-`u64` little-endian representation and can
be constructed only by strict 32-byte big-endian decoding. Multiplication
uses a private eight-limb schoolbook product and fixed 512-bit reduction; no
raw product or reducer is exposed. Squaring reuses multiplication. Inversion
rejects zero with a typed error and evaluates fixed exponent `p-2`; this is a
functional contract, not a constant-time or secret-use claim. The package does
not provide scalars, points, curve checks, or ECDH.

## Evidence

Unix and Windows BUILD wrappers run the independent F04b add/subtract, F04e
multiplication, and F04h square/inverse Python oracles. Rust tests replay the
exact boundary families and full deterministic sample digests through public
operations; the 4,096-row F04h replay is a mandatory optimized BUILD step.
Fast boundary replay takes about 1 second in debug tests. Scoped Tarpaulin
reported 100% (`126/126` source lines, 17.67 seconds including build). The
full F04h replay took 126.50 seconds in debug and 15.87 seconds in release
after compilation on the local Linux machine. These local runtimes support
the optimized BUILD choice and make no performance or timing-security claim.
F04f and F04i candidate-output mutation controls are separate from their
independent oracle controls. This is bounded functional evidence, not an
exhaustive proof or a constant-time claim.
