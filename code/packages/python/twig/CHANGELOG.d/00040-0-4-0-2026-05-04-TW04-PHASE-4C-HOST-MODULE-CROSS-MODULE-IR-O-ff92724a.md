## [0.4.0] — 2026-05-04 (TW04 Phase 4c — host module + cross-module IR ops)

### Added

- **Platform-independent syscall convention** — host-module calls
  (`host/write-byte`, `host/read-byte`, `host/exit`) are now lowered
  uniformly to `call_builtin "syscall" <num> arg` in the interpreter
  IR and to `IrOp.SYSCALL IrImmediate(num) IrRegister(arg)` in the
  compiler IR.  Syscall numbers match the CLR and JVM backend
  conventions established by the Brainfuck compiler:

  | Export          | Syscall num |
  |-----------------|-------------|
  | `host/write-byte` | 1         |
  | `host/read-byte`  | 2         |
  | `host/exit`       | 10        |

- **`_is_module_qualified(name)`** helper in `twig.compiler` —
  detects `module/export` patterns while correctly excluding the
  bare `/` division operator.

- **`"syscall"` builtin in `TwigVM`** — single dispatcher replacing
  the old per-name `host/write-byte` / `host/read-byte` / `host/exit`
  builtins.  Dispatches by syscall number and implements all three
  host operations.

- **`free_vars.py` guard updated** — module-qualified names (slash
  with non-empty prefix and suffix) are never treated as free
  variables, and the check now correctly excludes the bare `/`
  arithmetic operator.

- **Module-resolver refactored to use `directed-graph`** — the
  hand-rolled DFS topological sort is replaced by
  `topological_sort` from the `coding-adventures-directed-graph`
  package.  Cycle detection uses `strongly_connected_components`
  for accurate path reconstruction; `_cycle_path` reconstructs the
  exact `a -> b -> c -> a` string.
  `coding-adventures-directed-graph` is now a formal dependency in
  `pyproject.toml`.

### Changed

- `twig/compiler.py` — `_compile_apply` now emits
  `IIRInstr("call_builtin", dest, ["syscall", num, *arg_regs])`
  for module-qualified calls, replacing the former
  `IIRInstr("call", dest, [qualified_name, ...])` approach.
- `twig/vm.py` — removed `_inject_host_stubs` (the function that
  patched synthetic IIR stubs for `call "host/…"` targets) and the
  individual `host/write-byte` / `host/read-byte` / `host/exit`
  builtins; replaced by the single `"syscall"` builtin.
- `pyproject.toml` — added `coding-adventures-directed-graph` as an
  explicit runtime dependency.

### Tests

- `tests/test_host_calls.py` (new, 26 tests):
  - `TestIsModuleQualified` — 9 cases covering the slash helper.
  - `TestHostSyscallNumbers` — asserts the exact syscall mapping.
  - `TestCompilerSyscallEmission` — IR-level checks that the
    interpreter compiler emits `call_builtin "syscall" <num> …`.
  - `TestVMSyscall` — execution-level checks:
    - `write-byte` writes the correct byte to stdout.
    - `write-byte` masks values > 255.
    - `read-byte` returns the byte from stdin.
    - `read-byte` returns −1 on EOF.
    - Unknown syscall number raises `TwigRuntimeError`.
  - `TestFreeVarsHostCalls` — ensures host names are not captured
    as free variables and the `/` division operator is unaffected.

### Test metrics

  169 tests, 95.63% coverage (≥ 95% required).

