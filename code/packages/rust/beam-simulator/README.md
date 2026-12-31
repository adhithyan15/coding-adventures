# beam-simulator

Validating, recording, fault-injectable harness for the BEAM target.
Execution stays on real `erl`; this crate proves what the backend emits:
the FOR1 envelope, chunk walk, required chunks, and the `main/0` export.
