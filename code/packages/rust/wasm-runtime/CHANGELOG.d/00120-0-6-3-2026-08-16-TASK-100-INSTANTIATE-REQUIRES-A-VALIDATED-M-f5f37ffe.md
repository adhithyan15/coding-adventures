## [0.6.3] — 2026-08-16 (task #100 — instantiate() requires a validated module)

### Changed (breaking)

- `WasmRuntime::instantiate()` now takes `&ValidatedModule` instead of
  `&WasmModule`. This crate's own `ValidatedModule` doc comment always
  documented the intent that "downstream code (the runtime) can accept
  `ValidatedModule` instead of `WasmModule` to ensure validation is
  never accidentally skipped", but `instantiate()` never actually
  enforced it: it took a plain `&WasmModule` and never called
  `validate()` itself, so every `validate()` check -- including the
  memory/table allocation caps added for task #96's security review --
  was silently bypassable by any caller who called `instantiate()`
  directly instead of going through `WasmRuntime::validate()` first.
  Callers now call `validate()` (or `load_and_run()`, fixed to actually
  thread its own `validate()` result through instead of discarding it
  and re-passing the raw module) and pass the resulting
  `ValidatedModule` -- the guarantee is now a compile-time fact instead
  of a caller convention.
- Confined blast radius: outside this crate's own test suite, only
  `wasm-conformance`'s harness calls `instantiate()`, and it already
  called `validate()` first (it just threw away the `ValidatedModule`
  and re-passed `&validated.module` -- trivially updated to pass
  `&validated` instead). No other crate in the workspace calls
  `instantiate()` directly.

### Security

- Found via `/security-review` as a follow-up to task #96's memory/
  table allocation caps: those caps (and every other `validate()`
  check) were bypassable by any embedder calling `instantiate()`
  directly. Closed by making `ValidatedModule` the only way to reach
  `instantiate()` at all.
- A second `/security-review` round on this same diff found that
  `instantiate(&ValidatedModule)` alone wasn't the compile-time
  guarantee it claimed to be: `ValidatedModule.module` was still a
  public field in `wasm-validator`, so any crate could construct one
  directly with a struct literal, skipping `validate()` entirely. See
  `wasm-validator`'s own CHANGELOG (0.2.9) for that companion fix --
  this crate's `instantiate()` needed no further change, since it
  already only reads through the (now-private) field via `wasm_
  validator`'s public accessor.

