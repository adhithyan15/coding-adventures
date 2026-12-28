## Unreleased — #23858: locate collector-frame retention inputs

- Specify bounded external-debugger observations of the emitted native fixtures,
  preserving collector code, incoming registers and the original assertion.
- Record two traced Linux x86-64 observations: the helper case has literal
  candidates in two collector-frame scratch slots, while the 32-word stack-reuse
  comparison has none. The precise slots name the concatenated buffer.
- Explain the slots' normal-path initialization timing from the actual image's
  disassembly. This identifies current retaining locations, not the earlier
  producers of their contents, a collector fix or package qualification.
