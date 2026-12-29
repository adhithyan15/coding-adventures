## Unreleased — background work runs in slices of one lap

- **Behaviour change.** `DEFAULT_BACKGROUND_INSTRUCTION_SLICE` is 1; it was
  13. `board-vm-runtime` checks an instruction budget only at slice entry and
  after a taken backward jump, and `board-vm-device` gives every background
  slice a budget of 1 (BVM03, "Instruction Budget"). A slice therefore runs
  to the first backward jump the program takes, or to its end: one lap. A
  background `RUN` runs one lap at once and each eligible poll schedules one
  more, whatever budget is requested or configured. The server's own code is
  otherwise unchanged; the configured budget is still validated (1 to
  100,000) and passed to the device, which clamps it.
- `tests/owned_lifecycle.rs` no longer carries per-slice numbers as literals.
  A reference model, `lap_model`, interprets the fixture module's bytes with
  its own opcode table and the two rules above; instructions executed, stack
  depth, virtual time, open handles, ordered HAL records, the offset of a
  scripted write fault and the wire bytes of the `RUN_REPORT` are computed
  from it. A write fault meant for a scheduled slice is placed by asking the
  model how many writes the earlier slices make (`ScriptedHal::passing_writes`).
  Negative control: with the model's budget set to 13, five tests fail.
- The straight-line fixture of `max_budget_uses_independent_finite_fixture`
  now halts in the `RUN` slice itself: with no backward jump there is no check
  point after slice entry.
- New test `the_device_and_the_server_default_to_the_models_budget`.
- Tests that polled once right after connecting and required `Accepted` now
  wait for the first non-idle poll, within the helper's one-second limit. The
  single poll raced the kernel's accept queue and failed intermittently.
