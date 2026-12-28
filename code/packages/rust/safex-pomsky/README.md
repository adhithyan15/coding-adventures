# safex-pomsky

A grammar-driven Pomsky frontend with a syntax profile (P0a) and a first checked
CPU profile (P0b), specified in [SAFEX27](../../../specs/SAFEX27-pomsky-frontend.md).
P0b supports nonempty quoted literals and sequence, Unicode data, and explicit
whole-text/start/search scope. It constructs target-independent IR and always
uses the VM's checked constructor. Broader P0 syntax, captures and general
Pomsky compatibility remain separate work. No external compiler runs in this
library, and it has no fallback or backend-specific instructions.

```rust
use safex_pomsky::{parse, SourceLimits, PROFILE};
let ast = parse("'hello'", &SourceLimits::default()).unwrap();
assert_eq!(ast.profile, PROFILE);
assert_eq!(ast.literals[0].value, "hello");
assert_eq!(ast.literals[0].span, 0..7);
```

Single quotes are raw, including backslashes. Double quotes permit only escaped
backslash and double quote; an escaped letter n is refused. Empty and multiline
strings and Unicode literal text can be described by the syntax tree; eventual
matching eligibility is a separate lowering obligation. Outside strings, upstream
whitespace and `#` comments are skipped. Unknown punctuation survives lexing and
full-input parsing refuses it. Outside-profile diagnostics do not judge upstream
validity.

`SourceLimits` bounds source before lexer ownership, lexical pieces (tokens,
trivia and EOF), descriptor capacity, coordinate work, total decoded UTF-8 bytes
and parser depth. Pieces conservatively bound tokens: a comment also consumes
one piece. Default source/literal limits are 64 KiB; source hard ceiling is 1 MiB,
piece hard ceiling 65,536, default pieces 16,384, descriptor ceiling 16 MiB,
coordinate-work ceiling 8 MiB, and parser-depth default 8/ceiling 16. The flat
grammar does not support source nesting. These are logical bounds, not process
memory or allocator-exhaustion guarantees. Static diagnostics carry phase/category,
profile and UTF-8 byte ranges without quoting user input. No host authority is granted.

The inert [companion ledger](fixtures/p0a.json) pins canonical grammar bytes,
upstream source URLs/digests and independently authored values/ranges. It is
separate from the twelve-family Dart/Swift migration fixture corpus. Tests compare
native projections to canonical grammar-tool output, all ASCII literals and
representative Unicode, upstream whitespace, comments/multiline text, limits and
EOF. Owned negative controls corrupt raw decoding, byte ranges or trailing-input
handling; tests must detect each. Further owned controls inject invalid
ordinal/range/token projections and refused literal reservation to test fail-closed
stage handling. They do not replace the shared provider or process allocator. These are finite syntax checks, not official
executable differential matching, task coverage or readability data.

Regenerate with the existing `grammar-tools` application, from the repository
root (using its separately built executable on PATH):

```sh
grammar-tools compile-tokens code/grammars/pomsky/pomsky.tokens -o code/packages/rust/safex-pomsky/src/_tokens.rs
grammar-tools compile-grammar code/grammars/pomsky/pomsky.grammar -o code/packages/rust/safex-pomsky/src/_grammar.rs
cargo test --manifest-path code/packages/rust/Cargo.toml --locked -p safex-pomsky
```

Grammar changes update ledger digests. Tests never rewrite expected output or
invoke upstream processes. Runtime dependencies are existing repository language
crates; their transitive dependencies retain existing policy treatment. No new
dependency exception is granted. This slice does not establish full Pomsky support.

See [qualification scope](QUALIFICATION.md) for executed checks and measured coverage limitations.

## First checked CPU profile

```rust
use safex_pomsky::{compile, Options, Scope};
let pattern = compile("'hello' '🙂'", &Options {
    scope: Scope::Search,
    ..Options::default()
}).unwrap();
assert_eq!(pattern.find("xhello🙂!"), Ok(Some(1..10)));
```

`translate` returns inert public Pattern IR with source spans. `compile` always
calls `CheckedPattern::compile`; malformed IR, core budgets and runtime refusals
retain typed errors. P0b qualifies Boolean and selected-span outputs. Its read-only
`checked()` accessor has the generic VM contract; additional operations are not
claimed to reproduce a Pomsky dialect API. Compilation selects reference CPU
execution; source lowering contains no SIMD/GPU selection.

`Options` supplies independent source, IR-node and VM budgets, plus explicit
`Scope::{WholeText, AtStart, Search}`. The IR-node default is 4,096, hard ceiling
65,536. Scope constrains matching in IR, rather than filtering a completed first
match. Foreign leftmost-first/report-only ambiguity policies stay local to this
frontend; the SafeX language's stricter composition checks are unchanged. Empty
literals and all syntax beyond the admitted sequence profile are refused.

P0a describes decoded syntax; P0b additionally reproduces the pinned compiler's
per-literal emission behavior. CR emits LF and consumes the next scalar, dropping
it only if LF. Consecutive CRs therefore emit LF then CR; state resets at each
literal boundary. This is not whole-source normalization: bare CR does not end a
comment. Original source spans survive, and the bounded in-place transformation
never grows decoded storage. The VM and SafeX literals retain their own semantics.

Parity tests consume 148 immutable official Rust-flavor compiler outputs plus
five supplementary NUL/CR/comment/boundary observations. Rust regex 1.13.1 and an
independent finite literal model compare spans/Booleans under all three scopes.
The official CLI's own test engine is a different recorded version; its build is
not reproduced. Source/raw-response hashes are checked; observed regex output is
never used by the shipping translator. These fixtures are authored conformance
cases, not an estimate of regex task coverage. CPU resource-prefix tests separately
compare an independently built IR literal, and owned faults exercise scope/order,
budgets, invalid IR, storage refusal and emission mistakes.
