## Unreleased — canonical strict minus-one encoding (CLR11)

Remove the strict scalar emitter's obsolete full-width i32 -1 workaround now
that the simulator executes `ldc.i4.m1`. Exact artifact bytes use the canonical
one-byte opcode; actual execution coverage preserves distinct i32/i64 values.

