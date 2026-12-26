## Unreleased — #22950 — `has_opcode_handler`

- `VMCore::has_opcode_handler(op)` says whether a language registered its own
  handler for `op`, so a compiled engine can leave that op to the VM.
