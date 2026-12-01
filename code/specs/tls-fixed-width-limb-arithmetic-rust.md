# TLS Rust Fixed-Width Limb Arithmetic

## Status and relation to the mathematical contract

This document specifies the first Rust candidate for TLS-F03c. It binds the
mathematical operations in [TLS Fixed-Width Limb Add and Subtract](tls-fixed-width-limb-arithmetic.md)
to a small public Rust API. It does not extend the generic mathematical
contract and does not claim a proof or cryptographic timing property.

The selected package is `code/packages/rust/tls-limb-arithmetic`; its Cargo
package name is `tls-limb-arithmetic`. It exposes one fixed-width unsigned limb add-with-carry
operation and one subtract-with-borrow operation. It supports the explicit
widths 4, 8, 32, and 64 bits. This is a Rust-only first candidate; other
language lanes are not implied.

## Public API

The package exports:

```rust
pub enum LimbWidth { W4, W8, W32, W64 }
impl LimbWidth { pub const fn bits(self) -> u32; }
pub enum Bit { Zero, One }
impl Bit { pub const fn value(self) -> u8; }
pub enum Operand { A, B }

pub struct AddResult { pub limb: u64, pub carry_out: Bit }
pub struct SubResult { pub limb: u64, pub borrow_out: Bit }

pub enum LimbError {
    OperandOutOfRange { operand: Operand, width: LimbWidth },
}

pub fn add_with_carry(
    width: LimbWidth, a: u64, b: u64, carry_in: Bit
) -> Result<AddResult, LimbError>;

pub fn sub_with_borrow(
    width: LimbWidth, a: u64, b: u64, borrow_in: Bit
) -> Result<SubResult, LimbError>;
```

`LimbWidth` admits only the four listed widths; its `bits` accessor returns
4, 8, 32, or 64 accordingly. `Bit` is an enum, so callers cannot pass an
integer carry or borrow outside `{0, 1}`; its `value` accessor returns the
corresponding `u8` zero or one. Both operands are
represented by `u64`; the operation rejects either operand when it is not less
than `2^width`. It checks `a` first, then `b`, and returns the first error with
the offending operand name and declared width. Error text does not include
operand values.

For valid inputs, `AddResult.limb` and `SubResult.limb` are the low limb in
`[0, 2^width)`. Addition returns the true unsigned carry bit. Subtraction
returns the true borrow bit, with `no_borrow` represented by `Bit::Zero`; it
does not use an ALU's inverted no-borrow carry convention. The API publishes
no signed overflow, CPU flags, saturation, comparison, or multi-limb method.

## Intermediate ranges

For `B = 2^width`, addition may compute `u128(a) + u128(b) + u128(c_in)`.
For every supported width the maximum is `2B - 1`; at width 64 this is at most
`2^65 - 1`, which fits in `u128`. The low result and carry must satisfy
`a + b + c_in = limb + carry_out * B`.

Subtraction may compute `subtrahend = u128(b) + u128(b_in)` and compare it
with `u128(a)`. If `a < subtrahend`, the low result is `a + B - subtrahend`
and borrow is one; otherwise the low result is `a - subtrahend` and borrow is
zero. Since `B <= 2^64`, `a + B` is at most `2^65 - 1`, and each branch
produces a result below `B`. The signed identity is
`a - b - borrow_in = limb - borrow_out * B`.

An implementation may use a different operation sequence only if it preserves
these bounds and exact outputs. Wider multiplication and multiply-accumulate
are specified separately in TLS-F03e3 below.

## Independent candidate replay

The canonical source oracle and compact fixture are
[`code/specs/data/tls-fixed-width-limb-arithmetic/`](data/tls-fixed-width-limb-arithmetic/README.md).
The package build runs the corresponding standard-library Python oracle
check, then Rust integration tests call the actual public exports over the
same deterministic domains. The F03c tests stream rows in the oracle's documented decimal format
and compare candidate output SHA-256 values with the pinned F03b receipts:

- all 512 add and 512 subtract cases at 4 bits;
- all 131,072 add and 131,072 subtract cases at 8 bits;
- 128 boundary-grid and 256 seeded cases per operation at each of 32 and 64
  bits;
- every pinned edge vector and little-endian multi-limb reconstruction case.

The F03c test receipt uses the local repository SHA-256 package. The Python oracle
and its independent bit-serial model remain the expected-result source; the
Rust integration test does not replace or regenerate those expected hashes.
This evidence proves only the listed Rust API domains and vectors. Candidate
output mutation controls must demonstrate that changed result limbs, carry or
borrow bits, and limb order are detected against unchanged expected results.

The 64-bit sample fixture contains integers above `2^53 - 1`. Rust's
`serde_json` `u64` accessors must preserve them exactly, and the integration
test pins a maximum-`u64` boundary operand. A future JavaScript or other
binary64-backed JSON lane must use lossless decimal strings/hex or a lossless
integer parser and keep a boundary control; that portability work follows this
Rust candidate replay and is not part of this package.

The F03e3 extension also runs the standard-library F03e2 multiply oracle from
the package build. Its Rust integration tests replay all eight exact
operation/width input and output streams, then compare their count and digest
with the independent fixture receipts. The implementation-specific receipt
and mutation scope is described in the TLS-F03e3 section below.

## Timing and security boundary

This is a functional arithmetic implementation only. It makes no constant-time,
constant-work, side-channel, or compiler-output claim and is not approved for
secret-dependent cryptographic use by this specification. Range validation
returns on invalid operands, and subtraction reports a comparison-derived
borrow; neither the code shape nor these finite tests establish timing behavior.
A later timing review must name compiler version, optimization settings,
target/ISA assumptions, and the evidence actually checked before making a
narrow target-specific claim. Functional exhaustiveness and model correctness
are separate from that review.

## Separate deferred work

Source-to-model proof or a kernel-checked refinement is a separate future
verification child after this candidate. The separate multiplication contract
does not define field arithmetic or authorize its use in a field implementation.
Prime-field arithmetic, modular reduction, curves, and TLS composition remain
outside scope.

## TLS-F03e3 single-limb multiplication API

TLS-F03e3 extends this package with two operations from the
[mathematical multiplication contract](tls-fixed-width-limb-multiply.md):

```rust
pub struct WideProduct { pub lo: u64, pub hi: u64 }
pub struct MultiplyAccumulateResult { pub lo: u64, pub carry_out: u64 }
pub enum MultiplyAccumulateError {
    OperandOutOfRange { operand: Operand, width: LimbWidth },
    AddendOutOfRange { width: LimbWidth },
    CarryInOutOfRange { width: LimbWidth },
}

pub fn wide_mul(width: LimbWidth, a: u64, b: u64)
    -> Result<WideProduct, LimbError>;
pub fn multiply_accumulate(width: LimbWidth, a: u64, b: u64,
    addend: u64, carry_in: u64)
    -> Result<MultiplyAccumulateResult, MultiplyAccumulateError>;
```

The existing `Operand` and `LimbError` definitions remain unchanged, so
exhaustive matches in existing add/sub callers remain source compatible.
Both multiplication operations validate `a` before `b`; MAC then validates
`addend` before `carry_in`. Every input must be below `B=2^width`, and
errors identify the first invalid field without including its value. The
MAC-specific error maps invalid `a` and `b` to the corresponding existing
operand variants in its own error enum.

The implementation may use `u128`: the exact product maximum is
`(B-1)^2`, and the MAC maximum is `(B-1)^2+2(B-1)=B^2-1`. At width 64
these fit through `2^128-1`, the maximum `u128`. The results must satisfy
the mathematical low/high reconstruction equations and output range bounds.
MAC carry-in and carry-out are full limbs, not bits. Existing add/sub
operations and errors do not change.

Integration tests replay the exact F03e2 per-operation/per-width input and
output streams and pinned receipts through these public functions. They
retain the corpus's all-input 4-bit MAC and exhaustive 8-bit product domains,
structured 8-bit MAC cases, and deterministic wider samples. Invalid
representable arguments are checked separately for each API field. Fixed
expected outputs also drive swapped-output, omitted-addend, and truncated
carry mutations through the same result comparator. These checks establish
only the stated finite candidate domains and error cases. They make no timing,
constant-time, source-proof, field-arithmetic, or arbitrary-precision API
claim.
