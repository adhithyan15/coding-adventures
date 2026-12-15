# Check `Bits<N>` and its operations (VER04w slice 3)

The checker now types the hardware profile: `Type::Bits(u32)`, every row of VER04w
3.5, the width rule of 4.2, the excluded operators of section 6 and the reserved
names of 3.6. The slice-2 stub (W0202 "not yet implemented") is gone.

## What was added

- `src/bits.rs`: `BitsTy`, `MAX_BITS_WIDTH` (16), `MAX_BITS_INDEX` (15),
  `checked_width`, `checked_bound`, and the value functions of VER04w section 7
  (`add sub bit_and bit_or bit_xor bit_not shl shr sar extract concat zext sext bit
  ult ule ugt uge to_nat to_bits mask`). All total; a shift count or bit index is a
  `u64` compared with `N` before any narrowing. Held against a `u128` reference,
  exhaustively at `N = 1..=6`.
- `checker.rs`: `Type::Bits(u32)`; `DiagnosticCode::W0808` and `W0811`;
  `CheckerErrorKind::BitsRule(String)` (the whole message, so the section-6 refusals
  are fixed text); the five hardware built-ins `bits to_bits extract zext sext`,
  in scope only in a `profile hardware` document; `Bits` arms for `+ - * < <= > >=`
  `== !=`, unary `-`, `if`, `concat`, `bit_and bit_or bit_xor bit_not shl shr sar bit
  to_nat`, and the by-name refusals for `* div rem div_trunc rem_trunc rotl rotr
  popcount clz ctz`, unary `-` and a `Bits` shift amount.
- Backstop: a `Bits` type in an AST whose `profile` is not `hardware` is W0808 from
  `resolve_type`, so a hardware AST relabelled to `Profile::Pure` is still refused by
  `check_warrant` (and by `check_hardware`); a hand-built `TypeExpr::Bits` width is
  range-checked again (W0811).
- Fixtures: `code/specs/fixtures/warrant-profile-hardware-v1/` gains 130 documents
  (a positive and a negative per row of 3.5, every section-6 refusal with its
  message, the narrowing cases) and a `-- message:` header line; the four former
  `neg-w0202-*` documents are now `pos-bits-type-*`.
- Tests: `tests/bits_checker.rs` (result types, the cap at 16/17/32/64, narrowing,
  relabel backstop, a pure v1 document that names a model `extract`, the audited
  arms). The BUILD file runs it again under `--release`.

## Wildcard audit (VER04w 14, slice 3)

The spec's line numbers had drifted, so each site is found by content. "Arm" means an
explicit `Bits` arm was added; "wildcard right" means the wildcard stays and a
comment in the code says why.

| Site (function, construct) | Decision |
|---|---|
| `Type::is_assignable_to`, `_ => false` | wildcard right: `Bits<N>` is assignable to exactly itself (`self == target` above) |
| `Type::common_type`, `_ => None` | wildcard right: two `Bits` have a common type only when equal |
| `Type::fixed()`, `_ => return None` | wildcard right: `Bits` is not one of the eight fixed types |
| `Expression::Tuple`, component hints `_ => vec![None; n]` | wildcard right: a `Bits` expectation gives no hints |
| `Expression::List`, element hint `_ => None` | wildcard right |
| `project_type`, `_ => TypeMismatch("a tuple or record")` | wildcard right: `Bits` has no fields or components |
| `typecheck_literal`, `if let Some(Type::Nat) = expected` | right: an `Int` literal is never `Bits` (no width inference) |
| `typecheck_literal`, `if let Some(Type::FixedBytes)` / `Bytes` | right |
| `Some` / `Ok` / `None` expectation matches | wildcard right |
| `Err(e)`, `_ => Box::new(Type::Bool)` | right: `Result<Bool, E>` is not assignable to a `Bits`; refused where used |
| `len`, `at` | arm: `Bits` is a mismatch |
| `concat`, `(Type::Bits, Type::Bits)` | arm added: `Bits<A+B>`, `A + B <= 16`, first argument high |
| `concat`, `_ => "Matching sequences"` | wildcard right: `Bits` with a non-`Bits` is W0301 |
| `from_be` / `from_le` | arm: `Bits` is a mismatch |
| `to_int`, `to_nat`, `bit_and bit_or bit_xor bit_not shl shr sar bit rotl rotr popcount clz ctz div rem div_trunc rem_trunc` | arm: dispatch to `typecheck_bits_overload`; `to_int`, `checked_*`, `be_bytes`, `le_bytes` fall through to the existing "fixed-width operand" refusal |
| `unwrap_or`, `let Type::Option(inner) = o else` | wildcard right |
| `imin`, `imax`, `wxd_count`, `to_list`, `fixed<N>` (`is_assignable_to`) | right: `Bits` is not assignable to `Int` or `Bytes` |
| WX-D1 `take drop slice` sequence match | arm: `Bits` is a mismatch |
| WX-D1 hints (`take`, `replicate`) | wildcard right |
| `typecheck_binary` `+ - *` | arm: same-`N` `Bits` is the result; `*` is refused by name; mixed is W0301 |
| `typecheck_binary` `< <= > >=` | arm: same-`N` `Bits`, unsigned |
| `typecheck_binary` `== !=` | right: `common_type` (equal types only) |
| `UnaryOp::Neg` | arm: refused by name; `UnaryOp::Not` is `Bool` only (right) |
| `Expression::Conditional` | right: `common_type`, so mismatched arm widths are W0301 |
| `pty_of` | arm: `PTy::Opaque` (only a wildcard or binder pattern takes a `Bits`) |
| `check_pattern` (`None`, `Some`, `Ok`, `Err`, tuple) | arm: mismatch |
| `typecheck_match` (v0) | arm: not `Option` / `Result` |
| `collect_adts`, `inout_admissible`, `slot_shape`, `output` bound, `rejects`, `record_field`, binding `error_normalization` | arm: `Bits` is plain data / not a `Result` |
| `resolve_type`, `TypeExpr::Bits` | real checking: W0808 outside the profile, W0811 for a bad width, else `Type::Bits` |

The only `match` over `Type` in `checker.rs` or `binding.rs` that keeps a wildcard
arm is a "wildcard right" row above (`Type::fixed`, `is_assignable_to`, `common_type`
and the hint and projection sites listed there), each with its comment. Every
other `match` over `Type` lists `Type::Bits(_)` by name, so a future `Type` variant
fails to compile there rather than falling through.

## Spec notes (VER04w edited in this change)

- 3.1: the example's `add_c` body is on one line. The existing parser requires a
  `model` body to start on the line of its `=`; the two-line form is W0001.
- 4.2: two rows added: a wrong count of static arguments or operands is W0301
  (`ArityMismatch`, as for the other built-ins), and `Bits` in an AST whose profile
  is not hardware is W0808 from the checker.
- 6: a shift whose amount is a `Bits` value is the section-6 W0301, which wins over
  the "count must be a literal" W0811.
- 14: a note that `to_int` is not overloaded on `Bits`.

## Review fixes

- `bits::extract` is total at `hi = u32::MAX`: the field width is computed in `u64`
  (`hi - lo + 1` is `2^32` there and overflowed `u32`). Edge tests at `u32::MAX` for
  every public function of `bits.rs` (`extract`, `BitsTy::{extract, concat,
  extend_to, contains, new}`, `mask`, the shifts, `bit`, `concat`, `sext`,
  `to_bits` over the `i128` range).
- `check_hardware` refuses a `profile hardware` AST whose `version` is not `v1`
  with W0801 (VER04w 2 and 4.2: a profile requires `v1`); the parser already did.
- Spec: VER04w Status lists slices 1 to 3; 4.4 says W0808 is raised by parsing and
  checking; 4.1 says a checker-raised W0811 on a static argument spans the whole
  call (`Width` carries no span); VER04i's W0808 to W0813 row says what is
  implemented.
- README: the `sum_of` example is a complete document with its body on one line;
  `tests/bits_checker.rs` parses and checks it, and checks that the spec's 3.1
  example is byte-for-byte the fixture `pos-nibble-alu.warrant`.
- Fixtures: `neg-w0301-match-ok-pattern-on-bits`, `neg-w0301-match-err-pattern-on-bits`.
- A very long `+` chain still overflows a small thread stack in the parser (about
  678 terms on a 2 MB debug thread); that predates this slice and is tracked
  separately.
