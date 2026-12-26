## Unreleased — `bool` parameters, and McCarthy functions compiled again

- Three Oct rows pass a comparison result to a `bool` parameter, on all eight
  columns.
- McCarthy builtins declare integer results to the JIT, so functions that
  return or forward them compile again. Add `run_mccarthy_on_jit_traced`, which
  reports the functions that ran compiled, and test with it.
- Core prelude conformance: peek byte 0x00 and byte 0xFF on every column.
