## Unreleased — a background slice makes at most one waiting call

- **Behaviour change**, from the runtime: a slice also ends when a
  capability call that may have waited returns (BVM03, "Instruction
  Budget"). A security review found that with a background budget of 1 a
  program with no backward jump was one slice. `poll_background` is
  synchronous, so a straight line of `time.sleep_ms` calls kept the device
  from `STOP`, `RESET_VM` and `PING` for the whole program: about 49 hours
  for 8 KB of 65.5-second sleeps. A background slice now makes at most one
  waiting call, so the device returns to its transport between any two.
- Blink in the background now takes three slices per lap instead of one:
  to each sleep, then the backward jump alone. The first slice is 8
  instructions (setup and the first half), then 5, 1, 5, 5, 1.
- `DEFAULT_BACKGROUND_INSTRUCTION_SLICE` is still 1; its documentation states
  both bounds (instructions and waiting calls) and what the device cannot
  shorten: a single call.
- Documented for admission-policy authors, on `DeviceRequestAdmission` and in
  the README: a foreground fuel limit `b` admits up to `b - 1 + L`
  instructions, `L` being the code length, at most `MAX_PROGRAM_BYTES`.
- New `tests/background_sleep.rs`: a program of twenty 65.5-second sleeps
  and no jump sleeps once per poll; `PING` is answered between sleeps; `STOP`
  between two polls ends the run and nothing sleeps afterwards; left alone,
  the run makes exactly its twenty sleeps; a foreground budget stops at the
  first sleep that reaches it.
