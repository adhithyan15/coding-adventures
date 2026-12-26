## Unreleased — LANG83 A3 — host byte ops: review fixes

`host_read_byte` passes its end-of-input value as a `long` (`(J)J`). It was an `int`, so a value outside 32 bits was silently truncated.

