## 0.3.0 — 2026-05-14 (LANG43 phase 5 — calls + relocations)

Adds cross-function `call` lowering and external relocation surfacing.

**New CIR opcode:**

- `call callee_name, arg0, …, argN` — argument marshalling into the
  ABI's argument registers (System V: RDI/RSI/RDX/RCX/R8/R9 up to 6;
  MS x64: RCX/RDX/R8/R9 up to 4), then `CALL rel32` to the callee, then
  store RAX into the destination slot.
  - Self-recursive calls (callee == current function) emit
    `call_label(entry_label)` resolved within this function's bytes
    by the encoder's fixup pass.
  - Cross-function calls emit `call_rel32(callee_name, PltRel32)` and
    record an external relocation for the AOT linker to patch after
    all function bodies are concatenated.

**New public function:**

- `compile_function_with_relocs(ctx, ir, abi) -> (Vec<u8>, Vec<Reloc>)`
  — returns both the function bytes and the list of external
  relocations.  `compile_function` is unchanged for callers that
  don't need them.

Re-exports `x86_64_encoder::ExternalReloc as Reloc` for parity with
`aarch64-backend`'s `Reloc` re-export.

