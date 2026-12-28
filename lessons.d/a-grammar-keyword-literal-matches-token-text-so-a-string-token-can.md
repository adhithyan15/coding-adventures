---
category: Compiler / VM / language pipeline
---

# A grammar keyword literal matches token text, so a string token can be parsed as a keyword

### What went wrong

The Go Starlark pipeline returned wrong values with no error (#24128). Two
causes were in the shared front end, not the evaluator. A grammar literal such
as `"not"` matches any token with that text, so `"not" + x` parsed as
`not +x`. The indentation lexer also dropped the NEWLINE after a closing bracket
on its own line, so two statements became one.

### What to do

- Test an interpreter with string values that spell every keyword.
- Test multi-line bracketed literals followed by a statement starting with `-`
  or `(`.
- An unimplemented node or builtin must be an error. A default value such as
  `[]` or `nil` hides the gap.
- Before changing the shared lexer, run its oracle tests over every grammar.
