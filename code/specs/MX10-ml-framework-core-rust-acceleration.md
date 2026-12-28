# MX10 — `ml-framework-core` Rust acceleration via `matrix-rust-python`

## Revision: the injected accelerator (CI-S16, #22857)

This spec originally dispatched on a module-level flag, `_RUST_AVAILABLE`,
set at import time, and told tests to flip it by assignment.  **That design is
withdrawn.**  The implementation now diverges from the original text in the
following ways, all of them deliberate:

| Original text | Now |
|---|---|
| A module boolean `_RUST_AVAILABLE` decides dispatch | An accelerator *object*, `RustAccel`, passed to the operation, decides |
| Kernels and predicates are module functions | They are methods of `RustAccel` |
| "mocking trivial in tests (one symbol to monkey-patch)" | Tests inject an accelerator and never assign to another module's state ([CI-S16](./CI-S16-no-monkey-patching.md), CLAUDE.md rule 20) |
| The backend abstraction is premature | One small injected object is the abstraction (there is still no plugin registry) |
| The fallback suite "mocks `_RUST_AVAILABLE = False`" | It passes `RustAccel(None)` |

Why it was wrong: a flag that tests reassign is mutable state shared by every
caller in the process.  Forward and backward read it at different times, so
they could silently run on different backends.  And the only way to test the
Rust dispatch logic was to have the Rust extension, which CI never builds.

## Why this spec exists

[MX09](./MX09-matrix-rust-python.md) shipped a Python C extension
(`coding_adventures_matrix_rust_python`) that exposes the Rust
matrix execution layer (`matrix-ir`, `matrix-runtime`, `matrix-cpu`)
to Python with `Graph` + `Runtime` classes and bytes I/O.

The codebase already has three pure-Python framework veneers built
on top of `ml-framework-core`:

- [`ml-framework-torch`](../packages/python/ml-framework-torch/) —
  PyTorch-compatible API (`nn.Linear`, `nn.Sequential`, `optim.Adam`, …)
- [`ml-framework-keras`](../packages/python/ml-framework-keras/) —
  Keras-compatible API (`Sequential`, `Dense`, `model.fit`, …)
- [`ml-framework-tf`](../packages/python/ml-framework-tf/) —
  TensorFlow-compatible API (`tf.Tensor`, `tf.keras`, …)

All three sit on top of
[`ml-framework-core`](../packages/python/ml-framework-core/) —
specifically its `tensor.py` + `functions.py` modules that implement
the tensor type and the autograd-enabled op set
(`MatMulFunction`, `AddFunction`, `SoftmaxFunction`, …).

These ops are currently **pure Python**.  `MatMulFunction.forward`
in particular is a triple-nested for-loop over `tensor.data`
(`list[float]`), which is fine for unit tests with 2x2 matrices but
catastrophically slow for any non-trivial training workload.

MX09 Phase 5 (the original spec text) deferred this work to MX10:

> | Phase 5 | (Separately scoped, MX10.) Refactor any existing
> `ml-framework-*` consumer to use this binding under a conditional
> fall-back (`try: import coding_adventures_matrix_rust_python;
> except ImportError: use_pure_python_fallback()`). |

This spec is that follow-up.  Wiring the matrix-rust-python binding
into `ml-framework-core`'s op set delivers the speedup to all three
framework veneers (torch / keras / tf) for free, with zero changes
to their public API.

---

## What "Rust acceleration" means concretely

For each accelerated op family in `ml-framework-core/functions.py`, the
forward and backward methods ask the accelerator they were given:

```python
class MatMulFunction(Function):
    def forward(self, a: Tensor, b: Tensor) -> Tensor:
        ...
        if self.accel.should_use_rust_for_matmul(m, k, n):
            return self.accel.matmul_via_rust(a, b)
        ...  # pure-Python kernel
```

### The accelerator object

```python
@dataclass(frozen=True, slots=True)
class RustAccel:
    extension: Any | None              # None means: pure Python
    matmul_threshold: int = 4096       # M * K * N
    elementwise_threshold: int = 100_000  # cells
```

* `extension` is the only thing that touches Rust: an object with
  `run_graph_on_cpu(envelope_json: str) -> str`.  The real extension module
  satisfies that; so does a test's fake.
* `RustAccel(None)` is the pure-Python accelerator.  Every predicate returns
  `False` and every kernel helper raises `RuntimeError` if called anyway.
* The thresholds are constructor fields with the production values as
  defaults, so that a test can drive a tiny tensor down the Rust path.
* It is immutable.  A different policy is a different object.

### How it is supplied

* At the package boundary, `_default_accel.py` builds one object, once:
  `DEFAULT_ACCEL = RustAccel(load_rust_extension()[0])`.  This is the only
  place the package asks whether the extension is installed.
* `Function.apply(*args, accel=DEFAULT_ACCEL)` stores the accelerator on the
  function node as `fn.accel`, before calling `forward`.
* **Backward uses the same accelerator as forward.**  `backward` reads
  `self.accel`, and any operation a `Function` applies internally
  (`MeanFunction` calling `SumFunction`, `TransposeFunction` re-applying
  itself in backward, `MatMulFunction.backward`'s two matmuls) is given
  `self.accel` explicitly.
* Operators and tensor methods (`a @ b`, `a + b`, `a.sum()`) take no
  accelerator and use `DEFAULT_ACCEL`.  Code that wants another one calls
  `SomeFunction.apply(..., accel=...)`.

The default is bound when `apply` is defined, so reassigning the module
attribute afterwards does not redirect anything, and tests have no reason to.

**Recorded gap.** CLAUDE.md rule 17 says reusable code should not default to a
native backend.  `DEFAULT_ACCEL` does, so that the three framework veneers
keep their behaviour.  Removing the default means threading an accelerator
through every tensor operator and veneer layer, which is not done here.  The
`ml-framework-core` package also declares no capability for the FFI import.

## Why this design

**Why an injected accelerator rather than a module flag or a plugin system?**

A module flag makes dispatch a process-wide switch: it cannot differ between
two callers, and testing the other branch means patching.  A plugin system
(a `Backend` ABC, registration, discovery) is more than one backend needs.
The object in between is small: one frozen value holding the extension and two
thresholds, with the kernels as its methods.  It follows the shape of
`symbolic-vm`'s `VM.__init__(self, backend: Backend)`: policy arrives as a
constructor or call argument.  If a second backend lands, it has to provide
the same methods, and the call sites do not change.

**Why not move the whole `ml-framework-core` to Rust?**

`ml-framework-core` includes autograd graph construction (Python
objects with weak refs), parameter management, and per-Tensor
metadata — much of which is intrinsically Python-shaped.  The
op kernels are the only part that benefits from being in Rust.
Replacing the kernels under a Python abstraction is the minimal
surgery; rewriting the autograd in Rust is a much bigger MX (and
probably a different language path — `pyo3` / `pybind11` / `cxx`
style, not raw `python-bridge`).

**Why ml-framework-core and not torch/keras/tf directly?**

The three framework veneers all delegate their tensor math to
`ml-framework-core`.  Accelerating core gets all three at once.
Touching each veneer's forward path individually would triple
the surface and yield identical numerical results.

**Why conditional fallback at all (vs requiring the C extension)?**

* The C extension isn't on PyPI yet (Phase 5 of MX09).  Until then,
  any consumer that imports `ml-framework-core` needs the existing
  pure-Python paths to work without `pip install`-ing anything
  outside the framework itself.
* The C extension only exists for `{ubuntu, macos, windows} ×
  {py 3.10, 3.11, 3.12}` (per MX09 Phase 3b CI matrix).  Users on
  py 3.9 or aarch64-linux need the pure-Python fallback to keep
  the framework usable.
* The framework's own unit tests should pass with or without the
  C extension installed.  This is the same conditional-fallback
  ergonomic that NumPy uses (BLAS-accelerated when available,
  pure-Python C fallback otherwise).

---

## Where the code lives

**No new packages.**  All changes are in:

```
code/packages/python/ml-framework-core/
  src/ml_framework_core/
    _rust_backend.py             # load_rust_extension() + RustAccel
    _default_accel.py            # DEFAULT_ACCEL, built once
    autograd.py                  # Function.apply(..., accel=...)
    functions.py                 # each Function dispatches on self.accel
    tensor.py                    # pure Python autograd
  tests/
    test_rust_backend_parity.py  # NEW — Rust vs Python parity tests
    test_rust_backend_fallback.py # NEW — works without C extension
```

`_rust_backend.py` is the single place
`coding_adventures_matrix_rust_python` is imported, and every place that
calls into it is a `RustAccel` method there.  Importing that module does not
import the extension; `load_rust_extension()` does, and
`_default_accel.py` calls it.  `functions.py` never touches the binding.

---

## Phases

Each phase is a separately-PR'd, independently-reviewable change.
Same shape as MX09's phase plan.

| Phase | Lands | Status |
|-------|-------|--------|
| 0 | This spec. | **this PR** |
| 1 | `_rust_backend.py` skeleton + `MatMulFunction` dispatch + parity tests.  Only matmul.  Sets the pattern that subsequent phases follow. | pending |
| 2 | Elementwise op family: `AddFunction`, `SubFunction`, `MulFunction`, `DivFunction`, `NegFunction`, `PowFunction`, `AbsFunction`. | pending |
| 3 | Reduction op family: `SumFunction`, `MeanFunction`. | pending |
| 4 | Activation op family: `ReLUFunction`, `SigmoidFunction`, `TanhFunction`, `GELUFunction`, `SoftmaxFunction` (where matrix-cpu has a kernel). | pending |
| 5 | (Future, separately scoped — MX11.) Backward-path acceleration where it doesn't fit the forward dispatch shape (e.g. `MatMulFunction.backward` already calls `_matmul_2d` twice; phase 1 already gets that for free since both calls go through the dispatch). |

Phases 2-4 follow the exact pattern Phase 1 establishes.  Each
ships its op family's helpers in `_rust_backend.py` + the
`Function.forward` dispatch + parity tests for that family.
Each PR is small and focused so review stays tractable.

---

## Acceptance criteria for each phase

A phase merges when:

1. **The new fast path produces numerically equivalent results.**
   For f32 ops, "equivalent" means
   `abs(rust - python) / max(abs(rust), abs(python), eps) < 1e-5`
   (matches the matrix-rust-napi parity-test tolerance from
   MX08 Phase 2).  For ops that are exact (no floating point —
   reshape, transpose, copy), bit equality.
2. **The pure-Python fallback still works without the C extension.**
   `test_rust_backend_fallback.py` passes `RustAccel(None)` and re-runs the
   op families.  All pass.
3. **The fast path triggers at expected sizes, and its plumbing is checked
   without Rust.**  A fake extension, which interprets the matrix-ir-json
   envelope in f32, is injected to check the thresholds, the graphs, the byte
   conversions and that backward reaches the same accelerator as forward.
   The fake checks our reading of the IR, not `matrix-cpu`: only the parity
   suite, run against the real extension, checks that.  When the extension is
   absent those tests are **reported as skipped, never as passed**.  CI does
   not currently build the extension, so CI does not check parity.
4. **No regression on existing `ml-framework-{torch,keras,tf}`
   tests.**  Those packages have ~hundreds of tests collectively;
   they MUST all still pass with the new dispatch in place.

---

## Non-goals

To pre-empt overreach:

* **No GPU dispatch.**  `matrix-runtime`'s planner already supports
  Metal/CUDA via `matrix-metal` / `matrix-cuda`, but enabling those
  backends from `ml-framework-core` is out of scope here.  v0 only
  uses `matrix-cpu`.  GPU enablement is a separate MX (likely
  MX12) once we have a real workload that benefits.
* **No new ops.**  This spec accelerates the existing op set; it
  doesn't add new tensor operations.  New ops should go through
  the existing `Function` ABC pattern and may add their Rust path
  in the same PR.
* **No autograd-in-Rust.**  The Function/Tensor graph stays
  Python.  Only forward (and backward, via the same dispatch)
  kernels move to Rust.
* **No NumPy interop.**  Tensors remain `list[float]`-backed.
  NumPy is MX11+ territory (per the MX09 spec).
* **No bfloat16/float16/int8 dtypes.**  `matrix-cpu` supports f32
  in v0; everything goes through f32.  Other dtypes wait for
  matrix-cpu's expansion.
* **No batched matmul shapes beyond 2-D.**  `MatMulFunction`
  already errors on non-2-D inputs; that behaviour is preserved.
  Batched matmul (3-D+) is a follow-up that depends on
  matrix-runtime's batched MatMul lowering.
* **No async / `Runtime.run_async()`.**  Synchronous dispatch
  only.  GIL-bound; the Python side waits for Rust to return.

---

## How the accelerator looks in practice

```python
from ml_framework_core import RustAccel, Tensor
from ml_framework_core.functions import MatMulFunction

a = Tensor([1.0, 2.0, 3.0, 4.0], (2, 2), requires_grad=True)

a @ a                                                  # DEFAULT_ACCEL
MatMulFunction.apply(a, a, accel=RustAccel(None))      # pure Python
MatMulFunction.apply(a, a, accel=RustAccel(extension,  # any size in Rust
                                           matmul_threshold=0))
```

---

## Open questions

Deferred until the implementation PRs hit them:

* **Threshold tuning.**  `_MATMUL_RUST_THRESHOLD = 4096` is a
  back-of-the-envelope number.  Phase 1 ships a microbenchmark
  (`tests/bench_matmul_crossover.py`) that finds the actual
  crossover point on the dev machine; the constant gets adjusted
  based on the result.
* **Graph caching.**  Phase 1 builds a fresh `Graph` JSON for
  every matmul call (envelope path).  Phase N can switch to the
  `Graph` + `Runtime` class API where the parsed Graph is cached
  per-(m, k, n) shape triple.  Whether the caching wins is
  workload-dependent — same op repeated in a hot loop benefits;
  one-off ops don't.  Deferred until profiling justifies it.
* **Threshold per-op.**  Phases 2-4 each get their own threshold
  (e.g. AddFunction's break-even is different from MatMul's).
  Phase 1 establishes the per-op-helper pattern; subsequent
  phases each ship their tuned constant.
* **Configurability.**  Should there be an env var like
  `MXR_DISABLE_RUST=1` to force-fallback for debugging?  Phase 2+
  can add it if useful in practice.

---

## Relationship to other specs

* **[MX09](./MX09-matrix-rust-python.md) §"Phases"** —
  Phase 5 (last row of the phase table) calls out this MX10
  follow-up explicitly.  This spec is the answer.
* **[ARCH02](./ARCH02-rust-native-execution-backbone.md)
  §"Why this matters"** — the long-term roadmap puts ML
  framework acceleration as the headline use case for the
  Rust matrix execution backbone.  MX10 is the first delivery.
* **MX08** — sibling refactor for the TypeScript side.
  TypeScript's `matrix` package already delegates to
  `matrix-rust-napi` (MX08 Phase 2).  MX10 is the Python analog.
* **MX11+** — NumPy-flavoured surface for the Python binding.
  Once ml-framework-core's tensors can carry a NumPy array
  payload directly (instead of `list[float]`), the Rust dispatch
  can use `bytes_from_py(np_array.tobytes())` and skip even the
  pack/unpack.  Deferred.
