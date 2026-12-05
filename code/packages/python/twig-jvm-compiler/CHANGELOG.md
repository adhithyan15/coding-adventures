# Changelog — twig-jvm-compiler

## [Unreleased]

### Changed

- Port test suite from `pytest` / `pytest-cov` to zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner (`tests/run_tests.py`).

## [0.8.0] — 2026-05-04 — TW04 Phase 4g — stdlib/io end-to-end on JVM

### Added — stdlib/io runtime tests (`tests/test_stdlib_jvm.py`)

End-to-end tests proving that Twig programs importing the bundled
`stdlib/io` module compile and execute on the real JVM.  The headline
acceptance criterion:

```
(module hello (import stdlib/io))
(stdlib/io/println 42)
(stdlib/io/println (+ 17 25))
→ stdout: b"42\n42\n\n"   (JVM appends trailing byte = return of last form)
```

Tests cover: `println`, `print-int`, `newline`, `print-bool`, multi-call,
and a define-then-call pattern.  All 14 tests run on real `java` and skip
cleanly when `java` is not on PATH.

Note on JVM trailing byte: `_start` always writes the integer return value
of the last top-level expression as a raw byte via SYSCALL 1.  For a call
to `println` this return value is the return of the inner `host/write-byte
10` (ASCII newline = 10), so the JVM appends `b"\n"` after user output.
For `print-bool` the last write-byte call has ASCII return 101 (`'e'`), so
`"true"` becomes `b"truee"` and `"false"` becomes `b"falsee"`.

## [0.7.0] — 2026-05-04 — TW04 Phase 4d — multi-module JVM compilation

### Added — `compile_modules(modules, *, entry_module)` → `MultiModuleResult`

Driver function that accepts the topologically ordered list returned by
`twig.resolve_modules`, skips the synthetic `host` module, and compiles
every real module to a JVM class.  All modules share one `TwigRuntime`
register file (via `external_runtime_class`) so cross-module `invokestatic`
calls see a consistent register state.  The entry module receives
`emit_main_wrapper=True`; dependency modules do not.

### Added — `run_modules(modules, *, entry_module)` → `MultiModuleExecutionResult`

End-to-end driver that calls `compile_modules`, bundles every generated
class (including `TwigRuntime`) into a JAR via `jvm_jar_writer`, and
invokes `java -jar`.  Classes from `multi_class_artifact` (closure support
classes, Cons, Symbol, Nil) are deduplicated by filename before bundling.

### Added — `MultiModuleResult`, `ModuleCompileResult`, `MultiModuleExecutionResult`

New result types (all frozen dataclasses) that carry the shared runtime
artifact, per-module compilation results, and the entry class name for the
JAR manifest.

### Added — `module_name_to_jvm_class(name)` → `str`

Identity mapping from Twig module name to JVM internal class name.
`"user/hello"` → `"user/hello"` — forward slashes already serve as JVM
package separators so no conversion is needed.

### Fixed — cross-module user-module calls

`_Compiler._compile_apply` now recognises `VarRef` names containing `/`
as cross-module qualified calls (distinct from the `host/*` host-call path
added in Phase 4c).  Arguments are marshalled into param-slot registers and
`IrOp.CALL IrLabel("module/fn")` is emitted; the JVM backend then lowers
it to `invokestatic` on the foreign class.

### Added — exported functions passed as `extra_callable_labels`

`_compile_one_module` reads `module.program.module.exports` and passes
the list as `JvmBackendConfig.extra_callable_labels` so that dependency
modules' exported functions (which have no local `CALL` callers) are
emitted as public JVM methods rather than silently dropped.

## [0.6.0] — 2026-04-29 — multi-arity closures

Multi-arg lambdas like `(lambda (x y) (+ x y))` now run on real
`java`.  Pre-fix, every closure was silently treated as arity-1:
the closure subclass's `apply([I)I` only forwarded `args[0]` and
the lifted lambda's static method was emitted with
`num_free + 1` int params, dropping every arg past the first.

Frontend now records each lifted lambda's source-level param
count in `closure_explicit_arities` (parallel to
`closure_free_var_counts`) so the JVM backend's lifted-lambda
emission and per-closure `apply` forwarder reserve the right
number of int slots.

### Acceptance

* `((lambda (x y) (+ x y)) 4 5) → 9`
* `((lambda (a b c) (+ a (+ b c))) 1 2 3) → 6`
* `((make-add-pair 10) 4 5) → 19`  (capture + 2 explicit args)

All on real `java`.

## [0.5.0] — 2026-04-30 — mutual recursion + let-bound-twice + 3-deep curry

Three cross-region bug fixes that bring more Twig source patterns
to working state on real `java`:

- `(define (mk2 a) (lambda (b) (lambda (c) ...))) (((mk2 10) 20) 12) → 42`
  works (was a NullReferenceException on the second
  APPLY_CLOSURE because closure-returning closures didn't
  propagate the obj ref through APPLY_CLOSURE's int-only return).

The fixes break down as:

Two cross-region bug fixes that bring more Twig source patterns
to working state on real `java`:

### Fixed — mutual recursion (`(define (evp n) ...) (define (odp n) ...) (evp 8)`)

Failed pre-fix with "Duplicate IR label" because `_fresh_label`
used a per-region counter (`ctx.next_label`).  `evp`'s body
emitted `_else_0` and `odp`'s body also emitted `_else_0` — the
JVM backend's label collector rejected the duplicate.

Fix: bump the counter program-wide via `self._next_label_id`
(same convention twig-beam-compiler already uses).  Each label
gets a unique `_<prefix>_<idx>` suffix.

### Tests

The user's "complex programs" matrix verifies both fixes pass on
real `java` end-to-end.  All 46 existing tests still pass.

## [0.4.0] — 2026-04-30 — recursive heap programs flip to passing

The previously xfail-strict
`test_heap_list_of_ints_length` now passes — the headline TW03
Phase 3 acceptance criterion runs end-to-end on real `java`:

```
(define (length xs)
  (if (null? xs) 0 (+ 1 (length (cdr xs)))))
(length (cons 1 (cons 2 (cons 3 nil))))
→ 3   (stdout = b'\x03')
```

Was unblocked by ir-to-jvm-class-file v0.11.0 — obj-pool
caller-saves around CALL + ADD_IMM-0 obj-slot propagation.

### Removed

- The `xfail(strict=True)` decorator on
  `test_heap_list_of_ints_length`.  XPASS is no longer the
  result — it's an honest pass.

## [0.3.0] — 2026-04-30 — TW03 Phase 3e (heap primitives from Twig source)

Twig source containing `cons` / `car` / `cdr` / `null?` / `pair?` /
`symbol?` / `'foo` / `nil` now compiles via the JVM backend
(builds on the Phase 3b heap-op lowering work).  Non-recursive
heap programs run end-to-end on real `java`; recursive heap
programs hit a known JVM-backend obj-pool caller-saves
limitation that's tracked as a follow-up.

### Added — heap-primitive emission

- `nil` literal lowers to `LOAD_NIL`.
- `'foo` / `(quote foo)` lowers to `MAKE_SYMBOL` with the symbol
  name as an `IrLabel`.
- `cons` lowers to `MAKE_CONS dst, head, tail` (2 args).
- `car` / `cdr` lower to `CAR` / `CDR` (1 arg each).
- `null?` / `pair?` / `symbol?` lower to `IS_NULL` / `IS_PAIR` /
  `IS_SYMBOL` (1 arg each, result is an int 0/1 ready to feed
  BRANCH_Z).
- `_HEAP_BUILTINS` table maps Twig-source names to (op, arity)
  pairs; the apply-site dispatches uniformly.
- `compile_source` auto-routes to `lower_ir_to_jvm_classes`
  (the multi-class flow) when ANY heap opcode is present, not
  just when there are closures.  Cons/Symbol/Nil runtime
  classes get auto-included in the JAR.
- Free-variable analysis treats `_HEAP_BUILTINS` as globals so
  closures over `cons` / `car` / etc work.

### Test additions

- 8 new IR-shape tests covering each heap op's emission shape.
- 2 new arity-validation tests (`cons` requires 2 args, `car`
  requires 1).
- Real-`java` end-to-end test:
  `(car (cons 42 nil)) → 42` (passes).
- Real-`java` xfail-strict test for the recursive headline case:
  `(length (cons 1 (cons 2 (cons 3 nil)))) → 3`.  The IR shape
  is correct but recursion exposes a JVM Phase 3b limitation:
  CALL caller-saves only cover `__ca_regs` (int pool), not
  `__ca_objregs` (object pool), so the cons ref in the obj
  register gets clobbered before the recursive call returns.
  Will auto-flip to passing once a follow-up extends caller-saves
  to the obj pool — same shape as the JVM01 fix that unblocked
  recursion through int registers.
- All 45 tests pass + 1 xfail (strict).  91% coverage.

### Limitations

- Recursive heap programs hit the obj-pool caller-saves
  limitation noted above; non-recursive heap programs work
  end-to-end.
- `number?` and `print` builtins still raise (not yet wired —
  tracked separately in TW02.5).

## [0.2.0] — 2026-04-29 — JVM02 Phase 2d (closures from Twig source)

Completes the JVM closure trilogy: anonymous lambdas in Twig
source compile to a JAR that runs on stock `java -jar` and
returns the expected exit code.  `((make-adder 7) 35) → 42`
runs end-to-end on real `java`.

Mirrors what twig-clr-compiler shipped for CLR Phase 2d (and
twig-beam-compiler for BEAM Phase 2d) — same lambda-lifting +
free-variable analysis approach, just routes to the JVM
backend's Phase 2c.5 closure plumbing instead of the BEAM
apply/3 or CLR typed-locals path.

### Added — anonymous lambdas and closure invocation

- Anonymous `(lambda (x) body)` forms in expression position
  are lifted to fresh `_lambda_N` top-level regions via
  `twig.free_vars`.  The use site emits `MAKE_CLOSURE`.
- `Apply` whose `fn` slot is anything other than a known
  builtin or top-level function name lowers to
  `APPLY_CLOSURE`.  Covers chained calls like
  `((make-adder 7) 35)` and let-bound closures.
- `compile_source` populates
  `JvmBackendConfig.closure_free_var_counts` so
  ir-to-jvm-class-file emits the multi-class artifact
  (main + Closure interface + per-lambda Closure_<name>
  subclasses).
- `PackageResult` gains an optional `multi_class_artifact:
  JVMMultiClassArtifact | None` field — populated when the
  program contains closures so callers can package the full
  bundle.
- `run_source` packages the multi-class artifact via
  `jvm-jar-writer` and runs `java -jar` when closures are
  present; falls back to the existing single-class +
  `java -cp` flow for closure-free programs.

### Test additions

- `test_lambda_lifts_to_top_level_region` — IR-shape unit
  test covering MAKE_CLOSURE emission for a captured value.
- `test_closure_call_emits_apply_closure` — IR-shape unit
  test for chained closure invocation.
- `test_closure_make_adder` — end-to-end on real `java`:
  `((make-adder 7) 35) → 42` (stdout = `b'*'`).
- `test_closure_let_bound` — end-to-end:
  `(let ((adder (make-adder 7))) (adder 35)) → 42`.

## [0.1.1] — 2026-04-28

### Fixed — JVM01 paired fix: copy params to body-local holding registers

`_emit_function` now copies each parameter out of its arrival
register (`r2`, `r3`, …) into a fresh body-local holding
register at function entry.  Without this, a recursive body
read of `n` happened against the same register the upcoming
call's arg-marshalling overwrote — the caller-save in
`ir-to-jvm-class-file` then snapshotted the *already-clobbered*
value, defeating the fix.  Together with the
`ir-to-jvm-class-file` 0.6.1 caller-saves change, recursion
(e.g. `(fact 5) → 120`) now runs correctly on real `java`.

### Added

- `tests/test_real_jvm.py::test_recursion_factorial` — runs
  `(define (fact n) (if (= n 0) 1 (* n (fact (- n 1))))) (fact 5)`
  through real `java` and asserts stdout is byte 120.

### Removed

- "Known limitation: recursion (tracked as JVM01)" note — the
  limitation is gone.

## [0.1.0] — TW02 v1

### Added

- ``compile_to_ir(source)`` — Twig → ``IrProgram`` for the v1
  surface (integer arithmetic, ``if``/``let``/``begin``,
  top-level ``define`` for both values and functions,
  function calls including recursion — see 0.1.1 for the
  JVM01 recursion fix).
- ``compile_source(source)`` — full pipeline: parse + extract +
  IR emit + ir-optimizer + lower_ir_to_jvm_class_file → .class
  bytes.
- ``run_source(source)`` — write the .class file to a temp dir
  and invoke real ``java -cp <dir> <ClassName>``.  Returns the
  process's stdout / stderr / exit code.
- TW02 spec at ``code/specs/TW02-twig-jvm-compiler.md``.

### Notes

- Lambdas / cons cells / symbols / ``print`` raise
  ``TwigCompileError``.  TW02.5 adds them.
- Output is a single byte to stdout via ``SYSCALL 1`` — same
  convention ``test_oct_8bit_e2e.py`` uses for the existing
  Oct-on-JVM tests.

### Note

Recursion was a known limitation in 0.1.0 tracked as JVM01;
0.1.1 lands the fix (see entry above).
