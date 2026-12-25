## Unreleased — #18417 — the JIT's Lisp `car` fails too

- `op_registry`: the `Dynamic` family's comment drops its "one known exception". `lang_aot::jit_lisp`'s McCarthy callbacks now fail on a non-pair like every other implementation. Comment only.

