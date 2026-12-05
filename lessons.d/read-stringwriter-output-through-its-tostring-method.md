---
category: Compiler / VM / language pipeline
---

# Read StringWriter output through its toString method

The preflight mutation control compiles isolated source copies and captures
compiler diagnostics in a `StringWriter`. `StringBuilder` accepts a `String` or
`CharSequence`, not a writer; pass `messages.toString()` when assembling the
diagnostic text.
