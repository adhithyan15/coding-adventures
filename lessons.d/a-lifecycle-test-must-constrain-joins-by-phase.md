---
category: Rust
---

# A lifecycle test must constrain joins by phase

The WX-H generator test rejected every `.join()` in generated code. D184 had
added one permitted join for a healthy Windows worker, but only after its owned
OS thread handle signaled termination; timed-out or abandoned workers still
must never be joined. The broad string assertion failed on that correct path
and did not distinguish it from an unsafe wait.

Tests for lifecycle safety should constrain the phase and evidence around an
operation: the shared deadline starts before cleanup, the owned OS handle is
waited on with remaining time, failure takes the fatal path, and only then may
the healthy worker be joined. Assert that no joins occur outside that bounded
retirement path rather than banning the operation globally. Keep native
Windows tests for TLS teardown and withheld terminal output as the runtime
acceptance gate.
