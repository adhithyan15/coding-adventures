## Unreleased — a module image halts when `main` returns (#23054)

- `compile_module` put the entry function at byte 0. Loaded as a flat image,
  its `ret` jumped to `ra = 0` and restarted the program, repeating its side
  effects. `run_binary`'s return trampoline hid this. The image now begins
  with a six-word stub that calls the entry and halts (`ecall`, `a7 = 0`),
  and the entry is at `ENTRY_STUB_BYTES` (24). The stub sets `sp` to 64 KiB
  when it is 0, so a function that calls another can save `ra`.
- The stub ends in `jal x0, 0`, so an `ecall` that returns spins there. The
  image halts only in `riscv-simulator`: on bare metal with `mtvec = 0` the
  `ecall` traps to address 0 and calls `main` again.
- A module with no functions is now a bare halt, not a `ret`.
