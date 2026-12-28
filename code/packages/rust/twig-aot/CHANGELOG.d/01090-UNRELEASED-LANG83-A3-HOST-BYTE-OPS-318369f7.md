## Unreleased — LANG83 A3 — host byte ops: runtime helpers

`twig_runtime.c` gains `__twig_host_read_byte` / `__twig_host_write_byte` (binary mode, flush before read, sticky end of input, typed `host:` failures, SIGPIPE ignored) and the `Trap.Type` kind.

