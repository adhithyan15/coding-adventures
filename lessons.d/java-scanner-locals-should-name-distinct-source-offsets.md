---
category: Compiler / VM / language pipeline
---

# Java scanner locals should name distinct source offsets

### The compile failure

A scanner often has both a cursor before optional whitespace and a value start
after a quote. Reusing the same local name in an overlapping method scope is a
compile error in Java rather than creating a nested shadow.

### The fix

Name the separate coordinates by their role (`valueStart` and
`quotedValueStart`) so source positions remain clear and the method compiles.
