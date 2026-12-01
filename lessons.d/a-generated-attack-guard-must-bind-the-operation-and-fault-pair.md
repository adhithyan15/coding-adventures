---
category: Testing & coverage
---

# A generated attack guard must bind the operation and fault pair

The D021a build-plan validator already required an exact `(operation, fault)` pair, but the generated runner's preflight checked only that the attacked operation existed. A hand-edited or stale command could therefore select a real operation that did not bind the requested fault, run the honest suite, and appear to pass a negative control.

Emit the registered operation/fault pairs into the opt-in harness and validate the environment before dispatching any tests or calling an export. Keep that runtime check separate from plan validation: each guards a different boundary. Exercise the mismatch in a fresh subprocess that proves it exits before test execution, and keep a same-fault peer operation honest when the other operation is selected.
