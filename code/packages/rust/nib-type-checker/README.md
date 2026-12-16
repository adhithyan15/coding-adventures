# nib-type-checker

Rust type checker for Nib.

The checker tracks function-local `let`/parameter bindings plus module-scoped
`static` declarations. Static names are visible from every function, can be read
in expressions, and can be assigned with the declared type as context; a local
binding or parameter of the same name shadows the static.

## What is refused

Every refusal begins its message with the NIB00 id of the rule
(`nib.E05-return-type`, ...), and `check_source` never panics: a lexical or
syntax error is `nib.E26-syntax`. The rules are the refusal catalogue of
`code/specs/NIB00-nib-language.md`:

| Family | Ids |
|--------|-----|
| literals, types, operators, conditions | E01 E02 E03 E04 |
| return, arity, arguments, void values | E05 E06 E07 E08 E23 |
| names and scopes | E09 E10 E11 E12 E13 E14 E22 |
| constants, loops, statics | E17 E18 E19 E24 |
| entry point | E20 E21 |
| outside v1 | E25 (`while`, `*`, `/`, `%`, `let mut`) |
| syntax | E26 |

Not here: recursion and call depth (E15, E16), mixed precedence (E28), and
the implementation limit (E27). `tests/refusals.rs` has one row per program of
the hostile audit (#21481) and near-miss programs that must still be accepted.
