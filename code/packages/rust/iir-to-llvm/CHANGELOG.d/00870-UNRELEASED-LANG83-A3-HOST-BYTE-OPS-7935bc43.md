## Unreleased — LANG83 A3 — host byte ops: LLVM lowering

Lowered to calls of `__twig_host_read_byte` / `__twig_host_write_byte` in `twig_runtime.c`; narrow operands are widened, never truncated.

