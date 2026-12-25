## Unreleased - output streams are passed in

### Changed (breaking)

- `write` and `setOutputStreams` are removed. Call
  `createRuntime({ stdout, stderr })` and use the runtime's `write`,
  `callBuiltin` and `builtinClosure`. The library no longer binds
  `process.stdout` or keeps a shared, changeable stream setting.
- The module-level `callBuiltin` and `builtinClosure` no longer offer
  `__sys_write__`.
