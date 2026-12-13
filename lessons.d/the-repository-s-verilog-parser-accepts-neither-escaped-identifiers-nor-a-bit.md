---
category: Testing & coverage
---

# The repository's Verilog parser accepts neither escaped identifiers nor a bit-select inside an expression, so a read-back test of Verilog needs a translation that checks the escaping rules itself

### What happened

While writing the `hnl-verilog` read-back tests, the first parse of valid
Verilog failed: `Expected NAME, got "\\top"`. The `verilog-parser` grammar says
`NAME` in every identifier position, while the lexer emits `ESCAPED_IDENT` as
a separate token, so an escaped identifier (`\wire `, `\q#0 `) never parses.
A second probe failed on `assign y = a[0];`: `primary LBRACKET ...` is
left-recursive in the grammar and the engine parses `a` and stops at `[`.
Bit-selects work only as an lvalue.

### The fix and the rule

- The writer never emits a bit-select in an expression (input vectors are
  unpacked once with `assign {a1, a0} = a;`, outputs are one concatenation),
  which is also better Verilog (no width mismatch).
- The test translates each escaped identifier to a plain one before parsing.
  That translation is where the escaping rules are tested, independently of
  the writer: it rejects any unescaped word that is not a keyword, a bad
  terminator, a backslash anywhere else.
- A translation that merely renames identifiers would let a writer that
  forgot to escape pass; make it strict.

Do not "fix" the parser grammar from a writer's test suite: it is shared by
every language port. If a test needs a construct the parser lacks, keep the
emitted subset inside what it reads and say so in the spec.
