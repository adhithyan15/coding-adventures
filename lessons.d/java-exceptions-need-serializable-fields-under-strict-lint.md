---
category: Compiler / VM / language pipeline
---

# Java exceptions need serializable fields under strict lint

### The warnings

Custom exceptions inherit `Serializable`, so `javac -Xlint:all -Werror` warns
when a subclass omits `serialVersionUID`. Storing a non-serializable helper
such as `OptionalInt` in that exception adds another serialization warning.

### The fix

Declare the UID with `@Serial` and store simple serializable state (for example
an `int` plus a presence flag). Reconstruct the optional value in the public
accessor instead of storing the wrapper.
