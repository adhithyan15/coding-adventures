# Changelog

All notable changes to this package will be documented in this file.

## [Unreleased] - hostile input

### Security

- `load()` cycles and very long load chains are refused instead of overflowing
  the host stack (CWE-674).
- `range()` checks its length before building, up to 10,000,000 elements, and
  accepts only exact integers and a non-zero step (CWE-770, CWE-20).
- Variable names, dict keys, list indexes, resolver labels and module symbols no
  longer reach `Object.prototype` or array internals (CWE-1321, CWE-94). A
  missing dict key or list index is now an error.

### Changed

- **Breaking:** `interpretFile(path, files, options?)` takes a `SourceReader`;
  the package no longer imports `fs`.

## [Unreleased]

### Fixed

- A user-defined function no longer keeps executing its own instructions after
  `RETURN`. `CALL_FUNCTION` ran the callee with `vm.execute`, and `RETURN` sets
  `pc` to an index in the caller, so a callee long enough to have that index
  carried on there and could lose the result.
- A function that calls another function no longer has its own frame popped
  (and `None` pushed over its state) when the inner call returns.

### Changed

- Tests run on Node's built-in test runner through
  `@coding-adventures/test-bootstrap`; `vitest` and `@vitest/coverage-v8` are
  gone. Coverage is gated at 95% of lines and of branches, up from about 92% and
  87% (130 tests, up from 119).
- `BUILD` now type-checks and compiles with `tsc`, and the type errors that
  surfaced in `src/interpreter.ts` are fixed (no behaviour change).

## [0.1.0] - 2026-03-21

### Added
- `StarlarkInterpreter` class with `interpret()`, `interpretBytecode()`, and `interpretFile()` methods.
- `load()` support via LOAD_MODULE opcode override with file resolver pattern.
- Load caching: each file evaluated at most once, matching Bazel semantics.
- `FileResolver` type: function resolver, dict resolver, or null.
- `dictResolver()` convenience function for testing.
- `resolveFile()` internal helper for normalizing resolver types.
- `FileNotFoundError` for load resolution failures.
- Module-level convenience functions: `interpret()`, `interpretBytecode()`, `interpretFile()`.
- `Op` constant object with all Starlark opcodes.
- Mini Starlark VM (`createMiniStarlarkVM`, `registerMiniStarlarkHandlers`) for testing without the full starlark-vm package.
- Pluggable `compileFn` and `createVMFn` for dependency injection.
- Comprehensive test suite with 30+ tests covering bytecode execution, file resolvers, load caching, error handling, and all mini VM handlers.
