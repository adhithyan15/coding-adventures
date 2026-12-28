# safex-pomsky

The first syntax-only Pomsky frontend slice in [SAFEX27](../../../specs/SAFEX27-pomsky-frontend.md).
It uses generated native tables from canonical token/parser grammars and shared
`GrammarLexer`/`GrammarParser`. It recognizes quoted-literal sequences from pinned
Pomsky v0.12.0. Direct checked IR lowering, upstream executable conformance and
larger P0 syntax are subsequent slices. No matcher, backend selection or external
fallback is exposed.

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
