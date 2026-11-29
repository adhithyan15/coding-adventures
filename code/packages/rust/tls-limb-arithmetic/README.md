# tls-limb-arithmetic

This Rust package is the first fixed-width add/subtract candidate for the
repository-owned TLS arithmetic path. It provides one checked unsigned limb
addition with typed carry-in and one checked subtraction with typed borrow-in
at widths 4, 8, 32, and 64 bits. See the normative [Rust API and width
contract](../../../specs/tls-fixed-width-limb-arithmetic-rust.md) and the
underlying [mathematical contract](../../../specs/tls-fixed-width-limb-arithmetic.md).

The package is intentionally narrow. It has no arbitrary-precision type,
multiple-limb API, field arithmetic, curve logic, signed CPU flags, or
constant-time claim. Inputs are `u64` values checked against the selected
width; the outgoing subtraction bit is a true borrow. No operand value is
included in validation errors.

## Development and evidence

The integration tests call these public exports against the F03b compact
fixture and oracle receipts. They cover all 512 inputs per operation at 4
bits, all 131,072 at 8 bits, pinned boundary and seeded cases at 32 and 64
bits, and little-endian two-limb reconstruction. The F03b Python oracle is
run by `BUILD` before the Rust tests; candidate output digests are compared to
the oracle's unchanged receipts.

From the repository root:

```bash
python3 code/specs/data/tls-fixed-width-limb-arithmetic/oracle.py --check
cargo test --locked -p tls-limb-arithmetic
cargo clippy --locked -p tls-limb-arithmetic --all-targets -- -D warnings
```

These checks validate functional arithmetic only. Timing review and source to
model proof remain separate future work.
