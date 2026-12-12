---
category: CI & GitHub Actions
---

# A freeze gate keyed on package-name patterns must anchor them: ir-to-* matches iir-to-* unless it is anchored

The LANG106 compiler-IR freeze gate decides "is this a Route-A package?" from
dependency *names*. Route A is `ir-to-*`; Route B is `iir-to-*`, `semantic-ir-to-*`
and `mosaic-ir-to-layout`. An unanchored substring or regex match on `ir-to-` flags
every Route-B backend. Likewise `dartmouth-basic-ir-compiler` is Route A in Rust,
Python and Go but emits IIR in TypeScript, Ruby, Perl and Lua, and
`twig-ir-compiler` emits IIR everywhere, so name alone is not enough.

What to do: normalise every ecosystem spelling to one canonical name first, anchor
the pattern at the start (`name.startswith("ir-to-")`), make language-dependent names
an explicit table, and keep negative-control tests for each trap
(`code/scripts/tests/test_compiler_ir_freeze.py`). Also fail on an unclassified
`*-ir-compiler` so a new frontend cannot slip past the freeze unseen.
