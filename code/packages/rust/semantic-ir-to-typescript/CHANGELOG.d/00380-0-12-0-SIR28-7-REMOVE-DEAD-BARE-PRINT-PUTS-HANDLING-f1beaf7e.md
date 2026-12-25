## 0.12.0 — SIR28 §7: remove dead bare `print`/`puts` handling

Every frontend now emits `__sys_write__` instead of bare `print`/`puts`
(SIR28 Slices 4-6, all merged), so this backend's `print`/`puts` emit-name
entries are dead code. Removed the `"print"`/`"puts"` arms from the emit
helper-name match — unknown builtins already route through the generic
`__Sir.callBuiltin(name, args)` fallback, so no other emit path changes.

Requires `@coding-adventures/sir-runtime-core` >= 0.4.0 (which removes
`print`/`puts`/`putsOne` entirely — see that package's own changelog).

This is a breaking change for any SIR module that still emits bare
`print`/`puts` — none do, in this monorepo, as of SIR28 Slice 6.

Test suite: hand-built unit/integration tests that used bare `print`
purely to observe hand-constructed IR's output (unrelated to testing
print semantics itself) now build the equivalent `__sys_write__`
envelope (`terminator: "once"`, matching this backend's old bare
`print`'s always-newline behavior via native `console.log`), plus
`Feature::ConsoleIO`/`Feature::Strings` added to each affected manifest.
The `tests/run_with_node.rs`/`tests/polymorphic_operators.rs` inline
`__Sir` node-execution stubs were updated the same way, replacing their
`print`/`puts` functions with `write`.

