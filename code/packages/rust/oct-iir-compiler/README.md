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

Refused with typed errors: a non-literal port (`NonConstantPort`), `in` ports
outside 0..=7 (`InPortOutOfRange`), `out` ports outside {17, 21}
(`OutPortNotEncodable`, ING07 F4/Q1), direct or mutual recursion
(`RecursiveCall`), more than 7 nested calls (`CallDepthExceeded`), sources over
64 KiB (`SourceTooLarge`) and bracket/prefix nesting over 64
(`NestingTooDeep`). No backend compiles the `ingot8_*` builtins yet.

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
| Arithmetic, bitwise, comparison   | `in` + arithmetic/rotation intrinsics (host profile; see Ingot-8 below) |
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
