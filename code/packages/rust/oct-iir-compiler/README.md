# `oct-iir-compiler`

Oct frontend for the LANG VM AOT chain (OCT02 phase 3).  Lowers parsed
+ type-checked Oct programs to `interpreter_ir::IIRModule`.

`tests/compiled_u8.rs` checks addition for all 65,536 byte input pairs against
modulo 256 on both interpreted and explicitly compiled cache paths. This is a
different-width control for Nib's four-bit canary, not whole-backend coverage.
See the [canary contract](../../../specs/nib-u4-compiled-conformance.md).

## Usage

```rust
use oct_iir_compiler::compile_source;

let m = compile_source("fn main() { let x: u8 = 42; }", "oct_demo")
    .expect("compile");
assert_eq!(m.entry_point.as_deref(), Some("main"));
assert_eq!(m.functions[0].return_type, "i64");  // rewritten for AOT
```

## Profiles and the Ingot-8 builtins

`compile_source` is the **host** profile (unchanged: `out` prints through
`print_i64`, recursion is allowed, other intrinsics are
`Unsupported8008Intrinsic`). `compile_source_with_profile(src, name,
OctProfile::Ingot8)` lowers for the 8008-class core. The port is carried **in the
builtin name** (a port is part of the `IN`/`OUT` opcode, and IIR builtin
arguments are registers):

| Oct | `call_builtin` name | args | result |
|-----|---------------------|------|--------|
| `in(P)`, P in 0..=7 | `ingot8_in_<P>` | none | byte |
| `out(P, v)`, P in {17, 21} | `ingot8_out_<P>` | `v` | none |
| `adc(a,b)` / `sbb(a,b)` | `ingot8_adc` / `ingot8_sbb` | `a`, `b` | byte |
| `rlc` `rrc` `ral` `rar` (`a`) | `ingot8_rlc` ... `ingot8_rar` | `a` | byte |
| `carry()` | `ingot8_carry` | none | 0/1 |
| `parity(a)` | `ingot8_parity` | `a` | 0/1 |

### Refusals (typed `OctError`, never a panic; most carry the source `line`)

- ports: `NonConstantPort` (a port must be a bare integer literal), `in` ports
  outside 0..=7 (`InPortOutOfRange`), `out` ports outside {17, 21}
  (`OutPortNotEncodable`, ING07 F4/Q1).
- `RecursiveCall`: direct or mutual, dead code included, and recursion through a
  top-level `static` initialiser (those run at the top of `main`).
- `CallDepthExceeded`: the 8008 stack holds the PC in one of its 8 slots, leaving
  7 for nested calls, and the `_start` stub's `CAL main` uses the first. So `main`
  may nest at most **6** calls below it (`main -> f1 -> .. -> f6`); any other
  function is its own root and may nest 7. This matches `intel-8008-ir-validator`.
- `BodyStaticUnsupported` (a `static` inside a function body, which the host
  silently drops), `OutUsedAsValue` (`out` has no value), `VoidOperand`
  (`out(17, v())` with void `v`), `LiteralOutOfRange` (an integer literal that
  does not fit in 64 bits; the host lowers it as 0). A `bool` operand is legal
  (`adc(true, false)`, `out(17, carry())`): OCT00 lets `bool` coerce to `u8`.

- `BadStaticInitialiser`: OCT00 requires a static's initial value to be a literal
  (0..=255; `true`/`false` for `bool`). Under Ingot-8 anything else (a call, a
  name, an expression, `(3)`, 256) is refused, so initialisers contain no calls
  (the call-graph pass still counts any as calls from `main`, as defence in depth).
- `VoidValue`: a call to a void function used where a value is needed (`let`,
  assignment, `return`, call argument, condition, operator operand), found by
  scanning the emitted IIR for the empty register name. The host keeps its
  behaviour here (tracked in #21854).

Deliberately conservative: `(out(17, 1));` as a statement is `OutUsedAsValue`;
`out((17), 1)` is `NonConstantPort` (a port must be a bare literal); `out(017, 1)`
reads `017` as decimal 17. Of several over-limit roots the deepest is reported,
ties going to the first declared. `NestingTooDeep.line` is the line of the
enclosing top-level declaration (the parser backtracks before reporting).

No backend compiles the `ingot8_*` builtins yet.

### Hostile input

- `Lex`: a character Oct has no token for (`@ " * / [ . NUL`, non-ASCII) is a
  typed error with line and column on **both** profiles. Before I8-07 it panicked
  inside the lexer (`oct-lexer` gained `try_tokenize_oct`).
- `SourceTooLarge` (Ingot-8 only): over `MAX_SOURCE_BYTES` = 64 KiB, checked before
  lexing; exactly 64 KiB is accepted.
- `NestingTooDeep` (Ingot-8 only): the shared grammar parser's own guard of
  `PARSER_RULE_DEPTH_LIMIT` = 200 **grammar rule frames**, recognised through the
  parser's structured `is_depth_exceeded()` flag. It counts frames, not brackets:
  20 nested parentheses parse and 21 do not; 185 prefix `!`/`~` parse and 186 do
  not; 62 nested `if` blocks parse and 63 do not. Every prefix operator costs a
  frame, so mixing brackets and prefixes cannot slip past it. (The host keeps its
  historical `Parse(..)` error for the same refusal.)
- Compile time is not bounded by the 64 KiB cap alone. Measured in a debug build,
  the cost is in the **shared parser**, not here: for 64 KiB of `f();` statements
  (16,000) lex is about 0.5 s, parse about 2.0 s, type check 0.07 s and this
  crate's compile plus call-graph pass 0.14 s; for 32 KiB of `1+1+...` (16,000
  operands) lex 0.23 s, parse 0.31 s, compile 0.04 s. The call-graph pass uses
  hash-map name lookup and iterative walks, so it is linear.

## Where it fits

```
Oct source
   │
   ▼ oct-lexer + oct-parser     (phase 1)
AST
   │
   ▼ oct-type-checker           (phase 2)
verified AST
   │
   ▼ oct-iir-compiler           ← THIS CRATE
IIRModule
   │
   ▼ lang-aot                   (phase 4)
native executable
```

## V1 scope

| Compiles                          | Doesn't                                   |
|-----------------------------------|-------------------------------------------|
| Arithmetic, bitwise, comparison   | `in` + arithmetic/rotation intrinsics (host profile; the Ingot-8 profile above lowers them) |
| short-circuit `&&` / `||` and `!` | Strings (no STRING token in Oct grammar)  |
| `if` / `while` / `loop` / `break` | Body-level `static` (static-lifetime local) |
| User fns (i64 + void returns)     | Floating-point (8008 doesn't have FP)     |
| Local variables                   |                                           |
| **Top-level `static` globals**    |                                           |
| `out(port, value)` → stdout       |                                           |

**`static` module globals** (LANG-FULL O3): a top-level `static counter: u8 = 40;`
lowers to a module global (`global_load`/`global_store`) — shared across every function
and surviving across calls — not a per-function register. The initialiser runs once at
the top of `main`. A void function (`fn bump() { counter = counter + 1; }`) called as a
statement mutates it; reading it back yields the accumulated value on all 7 backends.
(Body-level `static` — a static-lifetime *local* — is not yet lowered; a local `let` may
not shadow a static.)

**u8 width & wrap** (LANG-FULL O2): Oct's only integer type is `u8` (the 8008 byte),
and arithmetic wraps modulo 256, so arithmetic/bitwise ops and unary `~` carry the
`u8` type_hint — every backend masks the result. `out(1, 200 + 100)` prints `44`
(not 300) and `out(1, ~0)` prints `255` (not -1). Comparisons stay `i64` (their 0/1
`bool` result is never masked). Because Oct has a single integer width, every integer
op is u8 by construction — there is no per-expression type to track.

**Logical NOT** (LANG-FULL O-!): unary `!` lowers through
`jmp_if_false`/`jmp`/`label` and materialises a clean 0/1 bool. It intentionally
does not share unary `~`'s bitwise `not` opcode (`not 0 = -1`, `not 1 = -2`),
so `if !(1 == 2) { out(1, 42); }` prints `42` on all 7 backends.

`out(port, value)` (LANG-FULL O-OUT) lowers to `call_builtin "print_i64"` — all 24
8008 output ports collapse to stdout — giving Oct its first observable output (its
`main` is void, so the exit code is always 0).  The remaining intrinsics (`in`,
`adc`, `sbb`, the rotations, `carry`, `parity`) still fail with a clean
`OctError::Unsupported8008Intrinsic` pointing at the dedicated Intel-8008 simulator
backend.

See [code/specs/OCT02-oct-rust-frontend.md](../../../specs/OCT02-oct-rust-frontend.md).
