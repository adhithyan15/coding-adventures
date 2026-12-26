## Unreleased — #22812 — the register limit comes from interpreter-ir

- `VMFrame::MAX_FRAME_REGISTERS` is now `interpreter_ir::MAX_FRAME_REGISTERS`, so the VM and the IIR verifier cannot disagree about the limit. The value is unchanged (65,536).

