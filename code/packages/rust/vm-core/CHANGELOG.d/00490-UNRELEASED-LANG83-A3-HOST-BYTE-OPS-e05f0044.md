## Unreleased — LANG83 A3 — host byte ops: injected byte capabilities

New `ByteInput` / `ByteOutput` traits and typed `HostError` (`VMError::Host`). `set_byte_input` / `set_byte_output` grant them; without a grant an op fails `Denied`. End of input is sticky, output is flushed before a read and at the end of every run, and nothing is written after a write failure.

