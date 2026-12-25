## 0.7.0 — 2026-06-22 — module globals (`_twig_globals`) run locally (x86-sim PR-S8)

The harness now resolves the **`_twig_globals` data symbol**, so an x86_64
program that reads/writes a module global runs on the simulator — closing the
last gap before the `_twig_globals`-using programs (E6 captured scalars, O3 Oct
`static`, AL6 ALGOL `own`) could only be executed on real Intel hardware / CI.

- The x86_64 backend lowers `global_load`/`global_store` to `lea rax, [rip +
  _twig_globals]` + a `mov` at `[rax + slot*8]`, recorded as a `PcRel32`
  relocation against `_twig_globals`. The harness reserves a zeroed
  **`_twig_globals` region** (512 × 8-byte slots) between the code and the heap
  and patches that `PcRel32` to its base — the same PC-relative fixup the real
  linker applies (`R_X86_64_PC32`), mirroring `code-packager`'s `.data` section.
  Globals zero-init at load (the whole address space starts zeroed), which is
  exactly the unwritten-global / `own` / `static` semantics.
- The matrix harness (`lang_matrix_x86.rs`) now compiles each function with
  `compile_function_with_globals` over a slot map collected from the module
  (`collect_global_slots`, replicating `twig-aot`'s), instead of the
  empty-global-map `compile_function_with_relocs`. Programs with no globals emit
  no such reloc, so the pre-globals cells are unchanged.
- **Executed proof:** the LANG-FULL **E6** program — a procedure `incr` sharing
  an enclosing-block `counter` (`counter := 40; result := incr(2)`) — runs on
  the **real x86_64 bytes** locally ⇒ exit **42**, the same value the matrix's
  NativeAot column asserts. (Oct `static`/ALGOL `own` cells reuse this exact
  path and can be added once their frontend PRs land on main.)

