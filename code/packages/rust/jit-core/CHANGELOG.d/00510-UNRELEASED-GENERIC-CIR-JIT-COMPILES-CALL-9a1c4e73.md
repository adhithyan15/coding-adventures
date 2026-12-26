## Unreleased — 2026-12-26 — `GenericCirJit` compiles `call` (#23695)

- A compiled function runs as a VM frame and yields each `call` to the VM, so
  callees may be compiled or interpreted, and call depth, register budget,
  step limit and traps match vm-core. Code that prints through the LANG108
  core prelude compiles again, `main` included.
- A call result's value kind is worked out from the callee for the argument
  kinds of the call (new `callees` module). A `call`'s type is never taken
  from the profile.
- A function with a tape (`load_mem` / `store_mem`) refuses a callee that may
  use the VM's memory.
- `Backend` gained `resumable`, `activate` and `compile_linked`, with defaults
  that keep other backends as they were. `specialise_metered` adds the
  per-instruction `vm_step` marker.
- `VMCore::execute` now runs a compiled entry point too, so
  `execute_with_jit` compiles `main` in fact and not only in the cache.
