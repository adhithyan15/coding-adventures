---
category: Rust
---

# A generator-context field must be initialized in every emitter module

A Rust generator context can have constructors outside its main source file.
Adding a field and updating only the primary module leaves sibling emitter
helpers uncompilable even when their code paths do not use the new feature.

Search the full package for every struct literal when extending a shared
context type, including child modules and test support. Initialize optional
fields explicitly in inactive paths so the compiler confirms each emitter's
feature boundary.

TODO: what went wrong, what the fix was, and what to do differently. Replace this line.
