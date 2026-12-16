---
category: Compiler / VM / language pipeline
---

# A fallible-looking frontend entry point that calls a panicking lexer helper is not a clean refusal: lex through the Result-returning API and map the error

`nib_parser::parse_nib` returns a `Result`, so every Nib frontend (`check_source`,
`nib-iir-compiler`, the CLR, JVM and WASM compilers) looked like it refused bad
text cleanly. It did not: it called `tokenize_nib`, which `panic!`s on a lexical
error, so a stray `$`, a BOM or a NUL byte killed the process. NIB00 N15 says a
lexical error is `nib.E26-syntax`, never a panic, and the conformance ledger had
24 `crash` cells that no type-checker work could reach (#21481, #21040).

The fix was at the root: a `try_tokenize_nib` that returns the lexer error, and
`parse_nib` turning it into a `GrammarParseError`, so every consumer is clean at
once. When a task says "never a panic on any input", grep the whole call chain
for `unwrap`, `expect` and `panic!` on the lexing step before trusting a
`Result` in the signature, and test with `catch_unwind` over lexically hostile
rows, not only over syntactically wrong ones.
