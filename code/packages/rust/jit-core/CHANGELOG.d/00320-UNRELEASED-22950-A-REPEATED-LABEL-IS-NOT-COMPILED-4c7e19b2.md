## Unreleased — #22950 — a repeated label name is not compiled

- Fix: the interpreter jumps to the first `label` of a name, `GenericCirJit`
  to the last, so `jmp L; label L; ret 1; label L; ret 2` returned 1
  interpreted and 2 compiled. `JITCore` now refuses such a function
  (`DuplicateLabel`, new), and `GenericCirJit` also keeps the first. Related:
  #22833.
