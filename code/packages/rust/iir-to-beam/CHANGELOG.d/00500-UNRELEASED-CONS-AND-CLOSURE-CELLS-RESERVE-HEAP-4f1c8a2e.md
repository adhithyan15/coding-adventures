## Unreleased — cons and closure cells reserve heap (LANG110, #23610)

- **Memory-safety fix.** A cons pair, `alloc_closure` and `call_closure`
  emitted `put_list` with no `test_heap`. A loop building 300 000 pairs ended
  in SIGSEGV on OTP 27. They now reserve two words per cell first;
  `call_closure` does so before `get_list`, because `test_heap` keeps only the
  variable registers.
- Found by `beam-strict-machine`'s load check, which rejected the module.
