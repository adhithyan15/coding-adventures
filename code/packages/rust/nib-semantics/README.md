# nib-semantics

The **reference interpreter for Nib**: an independent implementation of the
normative semantics in `code/specs/NIB00-nib-language.md` (sections N1 to N16
and the refusal catalogue E01 to E27).

Every Nib backend (native, LLVM, WASM, JVM, CLR, BEAM, the VM, the JIT, and
later the 4004 and Ingot-4) is compared with this crate. It is therefore
**independent of the compiler**: it depends on no other crate at all, and uses
none of `nib-lexer`, `nib-parser`, `nib-type-checker`, `nib-ir-compiler`, the
IIR or `vm-core`.

## API

```rust
use nib_semantics::{check, run, Outcome, DEFAULT_FUEL};

let program = check("static n: u8 = 0; fn main() -> u8 { n = 40 + 2; return n; }")?;
match run(&program, DEFAULT_FUEL) {
    Outcome::Finished { r, statics } => { /* (r, S) of NIB00 N11 */ }
    Outcome::OutOfFuel => { /* the "not finished" verdict of N16 */ }
}
```

* `check(&str)` / `check_bytes(&[u8])` return a `TypedProgram`, or a `Refusal`
  whose `id` is a catalogue id such as `nib.E01-literal-range`. They never
  panic, whatever the input.
* `run(&TypedProgram, fuel)` returns `Outcome::Finished { r, statics }`, the
  observable `(r, S)`, or `Outcome::OutOfFuel`. `r` is a typed `Value`
  (`u4`, `u8`, `bcd`, `bool`; a void `main` gives `u8` 0). `statics` maps each
  static's name to its final value. The default fuel is 10^9 steps.
* `call(&TypedProgram, name, args, fuel)` runs one function directly. It is not
  part of NIB00; it lets the operator-kernel test enumerate all 65,536 `u8`
  pairs without compiling 65,536 programs.

## Own lexer and parser (not `nib-parser`)

`nib-lexer` and `nib-parser` are generated from `nib.tokens` and `nib.grammar`.
NIB00's "Implementation status" records that they still accept `while`, `*`, `/`
and `print` (S19), that the lexer panics on bad bytes (S10), and that a
parenthesised expression once kept only its first variable (S1). An oracle must
not inherit that, the whole grammar is about thirty lines of EBNF, and a small
hand-written parser can be built with an explicit nesting counter and no
recursion over operator chains. So this crate has its own, in `lexer.rs` and
`parser.rs`.

## Layout

| File | What it does |
|------|--------------|
| `src/lexer.rs` | N15 byte-exact lexing; every lexical error is E26 |
| `src/parser.rs` | recursive descent, precedence climbing (N6), the closed E25 scan (N13) |
| `src/ast.rs` | arena AST, also used as the typed AST |
| `src/check.rs` | N1 literal typing, id precedence, scopes, call graph; E01 to E24 |
| `src/interp.rs` | N2 to N11 semantics, fuel (N16) |
| `src/limits.rs` | the documented E27 limits |
| `src/refusal.rs` | the catalogue ids |

## E27 limits

| Quantity | Limit | Guaranteed minimum |
|----------|-------|--------------------|
| Source size | 2 MiB | 1 MiB |
| Nesting (blocks, parentheses, prefix operators, call argument lists) | 100 | 64 |
| Operators in one expression | 100,000 | 1024 |
| Functions | 4096 | 256 |
| Consts, and statics, each | 4096 | 256 |
| Locals in one function | 1024 | 64 |
| Statements in one block | 65,536 | 1024 |
| Identifier length | 256 | 64 |

Exceeding one gives `nib.E27-limit`. No input can overflow the stack:

* The parser bounds nesting with a counter and parses operator chains with an
  operator-precedence loop (no recursion per precedence level).
* The checker's expression typing and the interpreter's expression evaluation
  use explicit work stacks, so their host-stack cost does not grow with nesting
  or chain length. Statements recurse once per nested block (at most 100).
* Statement kinds are separate small functions, because in a debug build every
  match-arm local gets its own stack slot and the recursive path pays for the
  largest one.
* Measured, debug build, worst case (every nesting level entered at the right
  end of all eight precedence levels, `main -> g -> f`, both bodies at the
  nesting limit of 100): `check` and `run` need between 384 and 416 KiB of
  stack, against 2613 KiB before the rewrite. The hostile tests run it on a
  1 MiB thread. 99 nested `if` blocks need between 256 and 384 KiB.
* `call` refuses (`BadCall`) a function that starts a call chain of more than
  2 edges, since only `main` is proved shallow by E16. It also rejects a
  `Value` whose number is out of range for its type.

## Not implemented: N17

Section N17 holds two proposals waiting on the owner. They are **not**
implemented: 14a (conversion built-ins `lo hi widen digit`) and 14b (mixed
precedence refused as `nib.E28-mixed-precedence`). Today `lo(x)` is
`nib.E10-unknown-function` and `a + b & c` means `a + (b & c)`. The places to
add them are marked `N17-14A` and `N17-14B` in `src/check.rs`, and the parser
already records which expressions were parenthesised.

## Tests

* `tests/catalogue.rs`: one negative test per example of the catalogue, with
  its exact id, and the N1 derived-id table.
* `tests/semantics.rs`: every worked-value table, the N5/N6/N7 programs, the
  accepted-programs table, Examples 1 to 5, and the guaranteed minimums.
* `tests/kernel.rs`: every operator over all 256 `u4` pairs and all 65,536
  `u8` pairs, against first-principles arithmetic computed in the test.
* `tests/hostile.rs`: random bytes, token soup, mutated programs, deep nesting,
  1 MiB sources; none may panic.

Run them with `cargo test -p nib-semantics`.
