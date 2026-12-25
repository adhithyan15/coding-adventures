## Unreleased — #22843: flush the instruction cache before running freshly written arm64 code

- `call_arm64_function_in_process` copied code into its own mapping, made it
  executable and called it without invalidating the instruction cache, so an
  AArch64 CPU could run stale instructions. It now installs code through
  `jit-loader-macos`'s `CodePage` (`MAP_JIT`, W^X, `sys_icache_invalidate`),
  and the duplicate `mmap`/`mprotect` code is gone.
- An out-of-range or misaligned function offset is now refused, before anything
  is mapped, with the new `AotError::BadEntryOffset`.
- An Apple Silicon unit test compiles and runs `fib` through this function.

