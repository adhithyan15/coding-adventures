---
category: Testing & coverage
---

# Assertion diagnostics can arrive on stderr after test summaries on stdout

A local mutation-control wrapper expected a Rust assertion diagnostic in stdout.
The test binary correctly failed with exit 101 and printed its summary there,
but the panic text was on stderr. The wrapper's diagnostic assertion failed
before it could run the mutant or restored replay. Its finally block restored
production source; the partial execution evidence was retained separately.

Capture both streams and inspect their combined text when checking a diagnostic,
while recording the process exit independently. Require compilation success,
the intended wrong-value failure, and the restored pass separately. A wrapper
failure or a compiler failure is not evidence that a semantic mutant was killed.
