## Unreleased — the emitted program passes its own output streams

- A module that prints now declares
  `const __sir_rt = __Sir.createRuntime({ stdout: process.stdout, stderr: process.stderr });`
  and calls `__sir_rt.write(...)`. `sir-runtime-core` no longer exports
  `write` or binds the process streams. Test stubs provide `createRuntime`.
