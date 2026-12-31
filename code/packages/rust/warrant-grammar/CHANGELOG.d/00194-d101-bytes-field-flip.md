## VOS-D101 byte-field record fault

- New composite fault `bytes-field-flip`: flips the lowest bit of the first
  byte of the first `Bytes`/`Bytes<N>` field of a record result, so an
  operation whose result is a byte array alone (a state-producing step) can
  be bound at all.
- Never inert by construction: a non-empty array keeps its length and changes
  its first byte, and an empty array gains a byte (the `flip-result-bit`
  convention for empty byte strings).
- Carries the shared `fieldflip` sabotage infrastructure like `field-flip`
  (`HARNESS_OPS`, `fault_for` gating, `check_attack`), so
  `WARRANT_EVIDENCE_ATTACK=<op>` aims it at one operation.
- Emitted only for bindings that name it; no existing harness changes.
- First use: the `wxf` fixture's `clear` state-producing step.
