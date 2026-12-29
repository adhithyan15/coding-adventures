## 0.36.0 - 2026-10-19 - measured operand-stack depth

Each method's `max_stack` is now measured by walking the emitted bytecode with
a stack-depth dataflow, as the JVM verifier does. It replaces a fixed `8`
(and `16` for `__callClosure`). The fixed value was too small for captured 3-D
and 4-D `double[]` stores and failed verification with `VerifyError: Stack size
too large`. An opcode the analysis does not model, an inconsistent depth where
branches join, or a stack underflow is reported as the new
`IIRJvmError::StackDepthAnalysis` instead of being emitted. `areturn` is now
the named `ARETURN` constant instead of a raw `0xB0`, which the analysis found.

Sizing `__callClosure` returns `StackDepthAnalysis` instead of panicking.
Descriptor slot counts and invoke pop counts use checked `u16` arithmetic.

