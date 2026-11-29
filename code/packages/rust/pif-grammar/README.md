# pif-grammar

Parse harness and tests for the **Proof Interchange Format** grammar
([VER32](../../../specs/VER32-proof-interchange-format.md) section 4).

The canonical grammar is `code/grammars/pif/pif.tokens` and `pif.grammar`; see
[its README](../../../grammars/pif/README.md) for what it fixes and what it
leaves to the trusted reader. This crate embeds both files with `include_str!`
and runs them through the repository's `GrammarLexer` and `GrammarParser`.

```rust
use coding_adventures_pif_grammar::{lex, parse};

let tree = parse("pif 1\nlogic 1\nprofile native \"x\"\nfeatures\nend 0\n")?;
assert_eq!(tree.rule_name, "file");
assert!(lex("nstr 1  0 \"a\"\n").is_err()); // a doubled space is a lexical error
```

## Tests

`cargo test -p coding_adventures_pif_grammar` runs both the grammar contract
tests and `tests/pif_oracle.rs`. The VER32 section 4.6 worked example lives in
`tests/fixtures/worked-example.pif`; a test extracts the block from the spec
and fails if the fixture has drifted.

## PIF-007 oracle preparation

`tests/pif_oracle.rs` is the **PIF-007a preparation slice**. It translates a
deliberately small grammar-AST subset into independent dense name, level, and
expression tables and an ordered declaration-call IR, then replays that IR
through the public kernel `Environment` API. Its golden IR is hand-written.
It does not invoke or inspect the PIF reader, and its expected calls are not
derived from a final environment.

This is not a reader differential and provides no reader-parity or correctness
evidence. It currently covers string-component names, the predefined zero
universe, `Sort 0`, zero-universe constants, and axiom/definition/theorem/opaque
declarations with no universe parameters. Goal validation returns an explicit
coverage gap, except that ProofSide's goal prohibition is exercised. Other
expressions, universe records, imports, nonempty features, numeric name
components, parameterized declarations, inductives, quotients, primitives,
literals, and projections return `UnsupportedByOracle` or remain outside the
tested subset. The four file classes have only the rules exercised here; this
module is not a complete implementation of VER32 class gates. Its Claim axiom
tests enforce the `Warrant.Assume.*` / profile-matching `Src.*` name shape
before a mock registration boolean; they do not compute or authenticate a
statement or prefix digest. Supported name/producer strings also check the
canonical Unicode escape rules.

PIF-007b remains responsible for an independent observation seam immediately
before actual reader/kernel dispatch, retaining attempted calls even on a
failed read, and comparing that trace with eligible oracle plans. Neither the
oracle nor its dev dependency is used by production code or certificate gates.
