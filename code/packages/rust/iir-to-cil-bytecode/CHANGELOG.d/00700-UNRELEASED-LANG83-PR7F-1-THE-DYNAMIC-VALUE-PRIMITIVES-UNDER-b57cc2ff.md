## Unreleased — LANG83 PR7f-1 — the dynamic-value primitives, under neutral names

- `OP_SUPPORT` declares the ten LANG83 PR7f dynamic-value primitives `Refused(NO_TAGGED_WORD_RUNTIME)`: the CLR holds dynamic values as objects (through `lang-aot`'s structural lowering) and links no tagged-word runtime. A test comment names `dyn_pair_new` (was `dyn_cons`).

