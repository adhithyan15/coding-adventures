---
category: Compiler / VM / language pipeline
---

# Generated grammar wrappers must recognize builtin punctuation token kinds

The first Rosie R0a wrapper checked `token.type_name` for `LBRACE` and `RBRACE`.
Shared grammar recognition passed raw groups, but conversion refused them and
the pre-parse nesting guard did not count their braces. Four initial package
tests failed. Custom `TEXT` literals worked, which isolated the mistake.

The shared lexer emits known punctuation as `TokenType::LBrace`/`RBrace` with
no custom name. Resolve both representations at the wrapper boundary; do not
interpret an absent `type_name` as absent punctuation. The wrapper now tests
raw-group structure and nesting limits using the actual shared provider.
Neither grammar recognition nor a literal-only test covers this distinction.

