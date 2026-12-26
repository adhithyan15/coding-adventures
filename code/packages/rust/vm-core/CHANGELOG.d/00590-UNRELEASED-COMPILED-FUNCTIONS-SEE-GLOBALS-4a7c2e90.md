## Unreleased — 2026-12-26 — compiled functions check globals; extensions drop them

- `CompiledFunction` is also given the VM's globals, so it can decline a call
  when they no longer bear out what it was compiled against.
- `register_opcode` drops registered compiled functions, and
  `has_opcode_extensions` reports extensions.
