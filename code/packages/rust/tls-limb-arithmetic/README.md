# tls-limb-arithmetic

This Rust package provides checked one-limb add/subtract and multiplication
operations for the repository-owned TLS arithmetic path at widths 4, 8, 32,
and 64 bits. See the normative [Rust API and width
contract](../../../specs/tls-fixed-width-limb-arithmetic-rust.md), the
[add/sub mathematical contract](../../../specs/tls-fixed-width-limb-arithmetic.md),
and the [multiply/MAC mathematical contract](../../../specs/tls-fixed-width-limb-multiply.md).

The package is intentionally narrow. It has no arbitrary-precision type,
multiple-limb API, field arithmetic, curve logic, signed CPU flags, or
constant-time claim. Inputs are `u64` values checked against the selected
width; the outgoing subtraction bit is a true borrow and multiplication's
outgoing carry is a full limb. No operand value is included in validation
errors. Existing `Operand` and `LimbError` remain unchanged; MAC has a scoped
error type for its added fields.

## Development and evidence

The integration tests call these public exports against the F03b and F03e2
compact fixtures and oracle receipts. Add/sub replay covers all 512 inputs per
operation at 4 bits, all 131,072 at 8 bits, and pinned samples at 32 and 64
bits. Multiply replay covers 256 4-bit products, 65,536 8-bit products, all
65,536 4-bit MAC tuples, 256 structured 8-bit MAC tuples, and the pinned wider
samples. Mutation controls run the actual public operations and compare
swapped limbs, an omitted addend, and a truncated full-limb carry against
unchanged fixture expectations. Both independent Python oracles run from
`BUILD` before the Rust tests; candidate output digests are checked against
the pinned receipts.

`tests/model_miter.rs` separately uses the existing bit-blaster, CDCL solver,
and DRAT checker to compare widened one-limb equations with bit-serial
recurrences over every bit-vector input at widths 4, 8, 32, and 64. The
receipt file pins the domain, exact CNF and DRAT digests, and checker result;
result/flag mutants must also produce SAT witnesses validated by an integer
oracle. This is finite circuit-model evidence only: it does not establish
source linkage, public API behavior, A2/PIF, or a VER31 claim rung.

From the repository root:

```bash
python3 code/specs/data/tls-fixed-width-limb-arithmetic/oracle.py --check
cargo test --locked -p tls-limb-arithmetic
cargo clippy --locked -p tls-limb-arithmetic --all-targets -- -D warnings
```

These checks validate the package API on the replayed cases and the stated
finite circuit model. Timing review and source-to-model proof remain separate
future work.
