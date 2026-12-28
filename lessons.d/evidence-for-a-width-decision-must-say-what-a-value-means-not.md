---
category: Compiler / VM / language pipeline
---

# Evidence for a width decision must say what a value means, not only its declared type

The JVM path narrows a module to `int` unless something shows it needs `long`.
After I/O was lowered to prelude calls, "any prelude function with an `i64` in
its signature" looked like a rule that needed no list of names. But
`__prelude_putchar(i64)` takes a byte, so every program that printed a line
became wide, and nine COBOL rows reached a backend path that could not emit
them.

### What to do

Name the functions whose `i64` carries a number, and test both sides: the ones
that must widen and the ones that must not. After changing a module-wide
decision, run the whole matrix, not only the new row.
