## Unreleased — P9: only the validated upload runs or is stored

- BVM22 migration step 1, "Validation on every slot load; a chunk after
  `PROGRAM_END` refused". No code change was needed: a chunk is accepted only
  while an upload is open, `PROGRAM_END` closes it, `PROGRAM_BEGIN` unloads
  the previous program, and `RUN_STORED` is not served. There is no slot load
  yet (no device serves `RUN_STORED`, no image loads a slot at boot), so slot
  validation holds vacuously; BVM22 records that.
- Tests: `tests/program_loading.rs`. A stateful property test (400 seeded
  sequences of 20 steps) mixes full uploads of valid and refused modules,
  wrong CRCs, partial uploads, stray chunks, a lone `PROGRAM_END`, `RUN` with
  every flag, `STORE_PROGRAM`, `RUN_STORED` with four payload shapes, `STOP`
  and `RESET_VM`, against a model of the validated upload: each module opens
  its own pin, so the pins the fake board opened say which bytes ran, and
  the stored bytes must be the validated upload. Two fixed cases cover a
  chunk after `PROGRAM_END` and `PROGRAM_BEGIN` unloading. The fake board
  now logs the pins it opens and the bytes it stores.
- Negative controls, each applied and restored: a chunk accepted after
  `PROGRAM_END`; `PROGRAM_END` leaving the upload open; `program_len` kept
  across `PROGRAM_BEGIN`; `PROGRAM_END` skipping validation; `RUN_STORED`
  served as `RUN`, as `STORE_PROGRAM` and as `STOP`. Each fails the tests.
