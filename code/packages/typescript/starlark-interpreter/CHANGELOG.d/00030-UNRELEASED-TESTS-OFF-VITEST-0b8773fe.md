## Unreleased - tests off vitest, hostile input

### Security

- `load()` cycles and very long load chains are refused instead of overflowing
  the host stack (CWE-674).
- `range()` checks its length before building, up to 10,000,000 elements, and
  accepts only exact integers and a non-zero step (CWE-770, CWE-20).
- In the built-in mini VM (`createMiniStarlarkVM`) only: variable names, dict
  keys, list indexes and module symbols find only what the program created, and
  resolver labels only a dict's own keys (CWE-1321). A missing dict key or list
  index is now an error. `createStarlarkVM` from `starlark-vm`, which a caller
  can pass as `createVMFn`, is **not** hardened by this.
- Mini VM: only records made by `def` can be called, so a dict literal carrying
  its own bytecode no longer runs, and function records cannot be subscripted
  (CWE-913). Pool operands must be in-range integers (CWE-129).
- Mini VM: a dict with a `toString` or `valueOf` key can be stored and printed;
  program values are no longer converted by calling their own entries.
- Mini VM: strings built with `*` or `+` are limited to 10,000,000 characters;
  repeat counts must be whole numbers, negative ones give `""` (CWE-770).

### Changed

- **Breaking:** `interpretFile(path, files, options?)` takes a `SourceReader`;
  the package no longer imports `fs`.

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

