## Unreleased: every function is netted

- Every function of the native module, `bluetooth_transact` and the protocol
  builders among them, turns a Rust panic into a Lua error
  (`native_panic: ...`) instead of aborting the interpreter (#24263).
- The BUILD tests on a `panic-probe` build, deletes that library whether the
  tests pass or fail, and checks the release library it leaves.

