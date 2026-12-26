## Unreleased — #22950 — only a variable names a label

- Fix: the interpreter reads a label name only from an `Operand::Var`, but the
  lift to CIR turns a `Str` into one, so `jmp L; label Str("L"); ret 1;
  label L; ret 2` returned 2 interpreted and 1 compiled. `JITCore` now refuses
  a function whose `label`, `jmp` or `jmp_if_*` has a label operand that is not
  a variable (`MalformedLabel`, new). `specialise` also drops such a `label`
  and leaves such a branch without a name, so `GenericCirJit` driven directly
  no longer takes one from a string.
