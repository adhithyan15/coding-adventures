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
| conversion built-ins and precedence (N17) | E28, and E07 E08 E01 E02 E09 E11 E12 E18 E24 for the built-ins |

Not here: recursion and call depth (E15, E16) and the implementation limit
(E27). `tests/refusals.rs` has one row per program of
the hostile audit (#21481) and near-miss programs that must still be accepted.

## N17: conversion built-ins and mixed precedence

NIB00 0.3.0 N17 added four built-in functions, the only conversions in Nib v1.
They are total, pure and not user-definable:

| Built-in | Signature | Value |
|----------|-----------|-------|
| `lo(x)` | `u8 -> u4` | `x mod 16` |
| `hi(x)` | `u8 -> u4` | `x div 16` |
| `widen(x)` | `u4 -> u8` | the same integer |
| `digit(x)` | `bcd -> u4` | the same integer (0 to 9) |

They live in the function namespace (declaring one is E11 or E12), follow the
call rules (E07, E08, E01), and a call is never a constant expression (E24,
E18).  The second N17 rule, `nib.E28-mixed-precedence`, refuses an additive,
shift or bitwise operator used unparenthesised as the direct operand of one of
a different level of those three (`a + b & c`; write `a + (b & c)`).  The
grammar tree already holds parentheses under `primary`, so the check reads the
tree's shape and needs no parser change.

## Port I/O (NIB00 N18)

`port_read(P) -> u4`, `port_write(P, v)` and `ram_port_write(P, v)` are
built-ins. `P` is an integer literal (ROM ports 0 to 15, RAM output ports 0 to
3), otherwise `nib.E29-port-selector`; `v` is a `u4`.
