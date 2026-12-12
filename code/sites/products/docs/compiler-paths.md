# How the language compiler paths fit together

Twig, Dartmouth BASIC and Brainfuck reach shared execution machinery through
Interpreter IR (IIR). Twig also has a separate Semantic IR path that produces
source code in another language. Understanding the boundary makes it possible
to ask a precise question: which frontend, checker, representation and runtime
actually handled this program?

This map follows source inspected at
[b8c46151789851bd285ee041d4d45468fbb22742](https://github.com/adhithyan15/coding-adventures/tree/b8c46151789851bd285ee041d4d45468fbb22742).
It records implementation connections, not a new compiler or backend test run.
The linked repository files make those connections inspectable; their current
versions can advance beyond this snapshot.

## Two shared representations

| Representation | What it carries | What consumes it |
|---|---|---|
| [Interpreter IR](../../../packages/rust/interpreter-ir/README.md), `IIRModule` | Functions and instruction operands, control flow, type hints, runtime operations and profiling state | The VM/JIT machinery and execution backends selected by the driver |
| [Rust Semantic IR](../../../packages/rust/semantic-ir/README.md), `semantic_ir::Module` | Explicit semantic nodes, scopes, closures, effects, optional types, source positions and feature manifests | Validators and source-language emitters, such as the TypeScript backend |

The two representations solve different problems. A source emitter produces an
artifact that still needs its target toolchain/runtime. An IIR execution path
selects a concrete value representation and execution backend. This map does
not establish a general Semantic IR-to-IIR adapter.

There is also an older [Python Semantic IR](../../../packages/python/semantic-ir/README.md)
following [SIR00](../../../specs/SIR00-semantic-ir.md). The Rust narrow-waist
design follows [SIR10](../../../specs/SIR10-narrow-waist-semantic-ir.md);
the two designs are intentionally incompatible.

## Twig: parsing, checking and IIR emission

```text
Twig source
  -> twig_parser::parse_to_ast
  -> grammar parse tree (CST)
  -> twig_ir_compiler::compile_ast
       budgets + check_cst + optional type-check gate
       -> borrowed-tree lowering
  -> interpreter_ir::IIRModule
```

The arrows above are implemented by
[`twig-ir-compiler`](../../../packages/rust/twig-ir-compiler/src/lib.rs).
Its source entrypoint checks the source budget before parsing. The CST
entrypoint validates the tree and calls `type_check_gate` before emission.
The optional gate invokes `twig_type_checker::check_cst_with_globals` for a
module with a typed-mode declaration. Strict errors stop compilation;
lenient errors are warnings; absent/off checking does not provide the same
admission guarantee.

The checker's diagnostics decide whether lowering proceeds. They are not a
proof object passed into the emitter. Separately, the
[emitter](../../../packages/rust/twig-ir-compiler/src/compiler.rs) records
selected parameter and return refinements on IIR functions. An annotation,
a type hint and a discharged obligation are different things.

The [module driver](../../../packages/rust/twig-module-driver/README.md)
and [`twigc_check`](../../../packages/rust/twigc/src/lib.rs) add their own
module-resolution and checking stages. One inspected AOT entrypoint,
`compile_module_macos_arm64_object_with_mode` in
[`twig-aot`](../../../packages/rust/twig-aot/src/lib.rs), runs the IIR
refinement pass before changing the module. Its mode controls how unresolved
obligations are handled. That callsite does not establish the same check on
every other backend entrypoint.

Refinement types are Twig's experimental focus: a range or membership contract
should constrain admitted programs, and guard facts must be justified on the
branch where they are used. The open
[Twig lab audit](https://github.com/adhithyan15/coding-adventures/issues/20864)
tracks branch soundness and call-boundary gaps. Strict syntax alone does not
establish whole-program soundness or correct execution on every backend.

## BASIC and Brainfuck enter IIR directly

[`lang_aot::compile_source_to_iir_at`](../../../packages/rust/lang-aot/src/lib.rs)
dispatches the three languages through different frontends:

| Language | Frontend entrypoint | Driver step after frontend emission |
|---|---|---|
| Twig | `twig_ir_compiler::compile_source` | Returns its IIR module |
| Dartmouth BASIC | `dartmouth_basic_iir_compiler::compile_source` | Returns its IIR module |
| Brainfuck | `brainfuck_iir_compiler::compile_source` | Applies `lower_brainfuck_for_aot` before returning the module |

The [BASIC IIR frontend](../../../packages/rust/dartmouth-basic-iir-compiler/src/lib.rs)
parses line-numbered BASIC and emits IIR directly. It coexists with
[`dartmouth-basic-ir-compiler`](../../../packages/rust/dartmouth-basic-ir-compiler/README.md),
which uses `compiler_ir::IrProgram` for the historical GE-225 route. The word
“IR” in both package names does not make their outputs interchangeable.

The [Brainfuck frontend](../../../packages/rust/brainfuck-iir-compiler/src/compiler.rs)
emits a `main` function with byte-cell and pointer hints and tape-oriented
operations. The driver's adaptation allocates an explicit tape, rewrites its
memory operations, widens narrow register hints for the shared AOT/LLVM model,
and supplies an integer process return. Byte-cell width is retained at the
tape load/store boundary. A walkthrough must say whether it runs the frontend
module or the driver's adapted module.

## IIR has several execution routes

```text
language frontend -> IIRModule
                       |
                       +-> VM wrapper -> vm-core interpretation
                       |
                       +-> JIT wrapper -> profiling / specialisation
                       |                   -> selected backend or fallback
                       |
                       +-> lang-aot target entrypoint
                            -> operation support check
                            -> target-specific lowering / representation
                            -> artifact -> matching runtime or host
```

This is a map of alternative callers, not a rule that every artifact travels
through the VM and then the JIT. Read the actual target entrypoint in
[`lang-aot`](../../../packages/rust/lang-aot/src/lib.rs) to find its passes.
For example, `compile_iir_to_llvm` checks LLVM operation support, checks
reserved function names, and performs its global/closure/heap/dynamic-value
lowerings before calling `iir_to_llvm::lower_iir_to_llvm`.

[`check_module_for`](../../../packages/rust/lang-aot/src/op_check.rs)
consults the selected backend's support table. The
[standard operation registry](../../../specs/LANG83-iir-standard-operation-registry.md)
distinguishes supported operations from explicit refusals. A backend's presence
does not imply support for every dynamic representation, builtin or program.

Names such as “JIT” need a second question: what executes the result? In the
inspected [Brainfuck wrapper](../../../packages/rust/brainfuck-iir-compiler/src/vm.rs),
the selected backend compiles specialised CIR to packed register-machine
bytecode and interprets that bytecode. Unsupported shapes can fall back to
the generic VM. That path is not evidence of native machine-code execution.

## Twig's Semantic IR translation path

```text
Twig source
  -> twig_parser::parse
  -> twig_parser::Program (typed AST data structure)
  -> twig_to_semantic_ir::compile
  -> semantic_ir::Module
  -> semantic_ir_to_typescript::compile
       structural validation + target capability checks
  -> Artifact containing TypeScript source
  -> target toolchain / runtime (a separate execution step)
```

The [frontend convenience API](../../../packages/rust/twig-to-semantic-ir/src/lib.rs)
calls the parser and lowerer. It does not call the Twig type checker. Here
“typed AST” describes the Rust data structure; it is not a statement that the
program passed refinement checking.

The [lowerer](../../../packages/rust/twig-to-semantic-ir/src/lower.rs) fills
function parameter type carriers with `None` on this path. It refuses selected
forms, including records/unions/type aliases, rather than translating the
entire evolving Twig language. Do not carry the IIR strict-mode guarantee into
this API or assume a refinement annotation survives translation as a target
runtime check.

The [TypeScript emitter](../../../packages/rust/semantic-ir-to-typescript/src/lib.rs)
validates the module and checks target features/intrinsics before emission.
Structural validity and capability acceptance do not prove source/target
semantic equivalence. Its
[documentation](../../../packages/rust/semantic-ir-to-typescript/README.md)
also explains that accepted optional types are currently widened to the
backend's dynamic value type. A successful source-generation call is not a
successful run of the generated program.

## Follow an example without overstating its evidence

These are starting points for inspecting the map, not fresh execution results:

| Question | Source example or test to inspect | Evidence available on this page |
|---|---|---|
| How does a tiny Twig expression enter IIR? | `compile_source`'s `(+ 1 2)` example in the Twig IIR compiler | Source-inspected parsing/gating/emission path |
| Where do BASIC and Brainfuck join the backend driver? | BASIC and Brainfuck rows in the [language matrix](../../../packages/rust/lang-aot/tests/lang_matrix.rs) | Source-inspected driver and declared test routes; no new backend execution |
| How are Twig closures translated? | [SIR closure integration tests](../../../packages/rust/semantic-ir-to-typescript/tests/twig_pairs_and_closures.rs) | Existing test source; not rerun for this map |
| What does the published Twig matrix checkpoint establish? | [LANG94 observation](../../../packages/rust/lang-aot/verification/LANG94-signed-comparison-2026-12-06/LANG94-observation.md) and its [publication scope](../../../packages/rust/lang-aot/verification/LANG94-signed-comparison-2026-12-06/publication-scope.md) | A retained historical result, separate from current-main qualification |

For a fresh execution claim, retain the source revision and exact input, emitted
IR/artifact, backend and tool/runtime versions, stdout/stderr and exit status,
expected behavior and a meaningful negative control. Missing tools and skipped
cells remain visible. Site-build checks validate this documentation's rendering
and links; they do not rerun the compiler examples.

## Read the contracts in more detail

- [Generic execution pipeline](../../../specs/LANG00-generic-language-pipeline.md)
  and [IIR contract](../../../specs/LANG01-interpreter-ir.md).
- [IIR package reference](../../../packages/rust/interpreter-ir/README.md),
  including validation, the operation registry and serialization boundaries.
- [Semantic IR design](../../../specs/SIR10-narrow-waist-semantic-ir.md),
  [Twig frontend](../../../specs/SIR11-twig-to-semantic-ir.md) and
  [TypeScript emitter](../../../specs/SIR12-semantic-ir-to-typescript.md).
- [Twig](../data/twig.product) and
  [Language Platform](../data/lang-platform.product) source records.

The [incremental delivery program](https://github.com/adhithyan15/coding-adventures/issues/21028)
tracks the detailed IIR chapters, executed Semantic IR walkthrough and individual
BASIC/Brainfuck pages. Those later deliveries can build on this map without
silently upgrading source inspection into runtime evidence.
