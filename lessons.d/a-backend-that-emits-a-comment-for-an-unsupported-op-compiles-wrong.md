---
category: Compiler / VM / language pipeline
---

# A backend that emits a comment for an unsupported op compiles wrong programs silently; unsupported ops must be errors

The Nib to Intel 4004 pipeline answered "I cannot lower this IR op" by emitting
an assembly *comment*: `CMP_NE`, `CMP_GT`, `AND_IMM` with an unusual mask and
`SYSCALL` all became `; ... no direct 4004 equivalent`.  Assemblers accept
comments, so `a != b` compiled, assembled, ran on both simulators, and
quietly produced a wrong answer.  The same habit lived in the front end:
an unknown operator returned its left operand, an unknown name loaded 0,
and `+?` (saturating add) emitted a wrapping ADD.  Two simulators that agree
with each other proved nothing, because the compiler had already thrown the
semantics away.

Do this: a lowering function has exactly two legal outcomes, real
instructions or an error.  A comment is acceptable only for the IR `COMMENT`
op and for a lowering that is provably empty (masking a 4-bit register with
0xF).  Back each backend with a table-driven test that lists every IR op and
asserts it either emits a non-comment instruction or raises, plus a static
scan for `return [f"; ..."]` fallbacks.  Review "default:" / `case _:` /
"unknown" branches in any pass for the same pattern: returning the input
unchanged is also fail-open.

A related trap found on the way: every literal and operator result went into
one scratch register, so `2 +% 3` computed `3 + 3`; and a parenthesised
sub-expression was dropped entirely because the `(` token was treated as a
leaf.  Test expressions with TWO non-variable operands and with parentheses,
not just `var op var`.
