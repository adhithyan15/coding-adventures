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

The evidence generator's `Cx` also has struct literals in the `inout` child
module. The first library check found both literals only after the main emitter
had been updated. Initializing the new tracking field to `None` at those two
inactive sites restored the build. When adding a context field, search all
modules for struct literals and run the owning package's library check before
continuing.
