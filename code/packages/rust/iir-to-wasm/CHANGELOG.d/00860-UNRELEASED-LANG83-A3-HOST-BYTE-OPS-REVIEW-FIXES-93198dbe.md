## Unreleased — LANG83 A3 — host byte ops: review fixes

`env.__host_read_byte` contract: any negative result is end of input, and a result above 255 traps `Trap.Overflow` instead of being stored. A module that reads now imports `env.__trap`.

