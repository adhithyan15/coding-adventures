# Evaluate `Bits<N>` (VER04w slice 4)

The ground evaluator runs a `profile hardware` document: `EvalValue::Bits`, every
form of VER04w 3.5, and the `example`s of a hardware document. The first hardware
document, the nibble ALU of 3.1, lands in `code/specs/hardware/`.

## What was added

- `codegen.rs`: `EvalValue::Bits { width, value }` (a variant, so the pinned v0 `Debug`
  hashes do not move; `size_of::<EvalValue>()` is still inside `READ_COPY_NODE_BYTES`,
  the const assert is unchanged). `Evaluator::eval_bits_call` evaluates `bits`,
  `to_bits`, `extract`, `zext`, `sext` (hardware documents only) and the overloaded
  `concat bit_and bit_or bit_xor bit_not shl shr sar bit to_nat` when the first operand
  is a `Bits`; `eval_binary` gains `Bits` arms for `+ - < <= > >=` (unsigned) and a
  refusal for `*`; `values_equal` compares width and value. The arithmetic is
  `src/bits.rs`, so the checker and the evaluator share one definition. A shape error in
  a hand-built tree (mixed widths, a non-canonical value, a literal out of range, wrong
  arity) is W0702, never a panic.
- `codegen::run_hardware_examples(file, limits)`: runs every `example` of a hardware
  document under `Evaluator::new_hardware` with a fresh work budget per example.
- `corpus.rs`, `warrant-corpus-gen/src/value.rs`: a `Bits` value is refused (VER04w 10:
  there is no `ir.bits` level).
- `code/specs/hardware/nibble-alu.warrant`; fixture `pos-worked-values.warrant` (every
  worked value of 5.1 as an `example`).
- Tests: `tests/bits_eval.rs` (the worked values; the nibble ALU on all 512 inputs;
  every operator against a `u128` reference, exhaustive at `N = 1..=4` through the real
  parser and checker, with nine mutant references that must each be caught; W0703 for
  the work and depth budgets; hand-built ill-typed trees). BUILD runs it again under
  `--release`.

## Wildcard audit (VER04w 14, slice 4)

Found by content (the spec's line numbers had drifted). "Arm" means an explicit `Bits`
arm was added; "wildcard right" means the wildcard stays and a comment says why.

| Site | Decision |
|---|---|
| `dsize`, `read_copy_footprint` (depth and children), `container_depth`, `leaves` | arm: a scalar; `container_depth` and `leaves` lost their `_ =>` and now list every variant |
| `EvalValue::as_bool`, `as_bytes` `_ => None` | wildcard right: `Bits` is neither |
| `as_u64`, `as_i128`, `as_fixed` | arm, `None`: no implicit integer view (`to_nat` is the way out) |
| `encode_tfv`, `encode_portable` | arm: `I<value>` (never read back; no corpus level) |
| `UnaryOp::Not`, `UnaryOp::Neg`, `Conditional`, `len`, `at`, `fixed`, `Err`, `to_bytes`, constructor patterns | arm: W0702 (the checker says W0301) |
| `eval_call` `concat` `_ =>` | wildcard right: two `Bits` never get there (`eval_bits_call` takes them first); a mixed pair is W0702 |
| `eval_binary` `Lt Le Gt Ge`, `Add`, `Sub`, `Mul` fast paths | arm: unsigned order, modulo `2^N`, refusal |
| `eval_v1_call`, `fx`/`int` | wildcard right: `as_fixed` and `as_i128` are `None` for `Bits`, and `eval_bits_call` has already taken every overloaded name on a `Bits` first operand |
| `div`/`rem` `_ =>` (the `Int` path), `take drop slice` `_ =>` | wildcard right: W0702 for a `Bits` operand |
| `eval_wxd_d1` `to_bytes` element match | arm |
| `values_equal`, `_ => l == r` | arm added: `Bits`/`Bits` compares the width as well as the value; the wildcard then handles only same-variant structural pairs, and any `Bits` against another variant is unequal under the derived `PartialEq` |
| `project`, `_ => None` | wildcard right: a `Bits` has no components |
| `match_pattern`, `_ => false` | wildcard right: `Bits` is opaque to `match`; `_` and a binder are handled above |
| `corpus.rs` `encode_stream_value`, `typed_json` | arm: refused (v0 cannot encode it) |
| `warrant-corpus-gen` `Value::from_eval` | arm: refused as a `level` error |
| `driver.rs` `value_drives_big`, `value_nonempty` `_ => true` | wildcard right: the driver refuses a hardware document, so a `Bits` never drives an exercise |

## Review fixes

- A shift count or bit index that does not fit a `u64` saturates to `u64::MAX`
  (was: `as` truncation, so `shl(9, 2^64)` returned 9); `bits<N>(k)` with such a `k`
  is W0702. `EvalValue::as_u64` is unchanged.
- `==` and `!=` on `Bits` check the shape of both operands like every other operator
  (W0702 for a `Bits` against an `Int`, mixed widths, a non-canonical or zero-width
  value); a pass-through of a non-canonical value is not inspected.
- A static argument on an overloaded name (`shl<8>(a, 1)`, `to_nat<8>(a)`) is W0702.
- Tests: the two mutants `AddNoWrap` and `ExtractOffByOne` now differ only where the
  mutation shows, and every mutant is asserted killed at each width 1..=4 (the one
  equivalence, `ToBitsTruncating` at `N = 1`, is asserted exactly); `bits<N>(k)` for
  every `k` in decimal and hex is in the sweep; out-of-range literals are refused by
  the checker.

## Not changed

No semantic divergence from VER04w. Two decisions the spec left open are written in
its slice 4 section: a `Bits` node charges one work unit (no `ceil(w/8) - 1` extra for
a shift), and the overloaded names are claimed by a `Bits` first operand.
