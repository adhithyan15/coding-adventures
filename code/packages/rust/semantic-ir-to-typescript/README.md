# semantic-ir-to-typescript

First backend for the narrow-waist Semantic IR.  Lowers
[semantic-ir](../semantic-ir/) modules into **self-contained**
TypeScript source code — no external runtime imports; the runtime
helpers are inlined into every generated file.  Implements
[SIR12](../../../specs/SIR12-semantic-ir-to-typescript.md).

## Pipeline

```text
semantic_ir::Module
   │
   ▼  semantic_ir_to_typescript::compile
Artifact {
    filename: "<module-name>.ts",
    source:   <inlined runtime + generated user code>,
    metadata: { bytes, line_count, ... },
}
```

## Public API

```rust
use semantic_ir_to_typescript::{compile, TypeScriptBackend};
use semantic_ir::Backend;

// Direct entry:
let artifact = compile(&sir_module)?;

// Or via the Backend trait:
let backend = TypeScriptBackend::new();
let artifact = backend.compile(&sir_module)?;
```

## Capability declaration

The TypeScript backend accepts these SIR features:

- `Closures` — JS function objects with bound captures.  A *strict*
  closure (SIR10's `lambda` marker — a Ruby lambda, every Twig closure)
  carries an inline check that raises SIR's `ArgumentError` on a wrong
  argument count (through `__SirExc.raiseError` when the module imports
  the exception runtime, so `rescue ArgumentError` catches it).
  `sanitize_ident` escapes the names the emitter binds around user code
  (`__Sir*`, the wrapper's `_a`, `__l`, `__kw`, `__exc`, and `Map`/
  `Object`/`Error`), plus `await`/`implements`; non-finite floats are
  `1e999`-style literal arithmetic — SIR10 "Generated names", issue #18466.
  A *variable* whose SIR name is also one of the module's functions' names
  is emitted as `_$sir_esc_l<sanitize_ident(name)>` (`var_ident`), so it
  cannot shadow the function: SIR keeps the two namespaces apart, and
  Ruby's `def f; 40; end; f = 2; f() + f` is 42 (issue #18485).  The same
  holds for SIR's other two namespaces: a module global spelled like a
  function is `_$sir_esc_g<name>` (`global_ident`; `let f` beside
  `function f` was a redeclaration), a variable spelled like a global is
  renamed like one spelled like a function, and a constant spelled like a
  function or a global is `_$sir_esc_c<name>` (`const_ident`) at its
  `const` declaration and every read.
- `Pairs` — lowered to `__Sir.Pair` in the inlined runtime.
- `Symbols` — interned strings via `__Sir.intern`.
- `Strings` — TypeScript `string`.
- `DynamicTyping` — every value is `__Sir.Val`.
- `OptionalTypeAnnotations` — accepted but currently widened to
  `__Sir.Val`; type-narrowing in generated code is a future change.
- `MutualRecursion` — JS hoisting handles this naturally.
- `Globals` — module-level `let` + a `_init()` invocation.
- `DefaultParams` (P2b) — a parameter's default lowers to a TypeScript-native
  default: `name: __Sir.Val = <default>`. The SIR semantics (evaluated per call
  in the callee's parameter scope, free to reference *earlier* params) match TS
  native defaults exactly, so it is a direct inline. A `DirectCall` may omit
  trailing defaulted arguments; the emitter emits only the args present (no
  padding) and the native default fills the rest. So `def f(a, b = a + 1)`
  emits `function f(a: __Sir.Val, b: __Sir.Val = __Sir.add(a, 1))`, and `f(5)`
  emits `f(5)`.
- `KeywordParams` (KW3) — keyword parameters and arguments lower to the
  conventional "options object". TypeScript has no native keyword arguments, so
  a function's `Keyword` params collapse into ONE trailing `__kw` parameter,
  destructured in the body prologue (required keyword → bare name, optional →
  its default): `def f(a, x:, y: 1)` emits
  `function f(a: __Sir.Val, __kw: __Sir.Val)` with
  `const { x, y = 1 } = (__kw ?? {}) as { [k: string]: __Sir.Val };`. On the
  call side every `KeywordArg` collapses into one trailing object literal:
  `f(1, y: 2)` emits `f(1, { y: 2 })`. Direct lowering, no runtime helper.
- `SymbolicExpr` / `PatternMatching` (SIR23) — a compiled Wolfram/Macsyma/
  Maxima program's symbolic-expression and pattern/rewrite nodes
  (`SymSymbol`/`SymApply`/`SymPatternBlank`/`SymPatternNamed`/`SymRule`/
  `SymReplaceAll`) construct/consume a real term-tree value at runtime via
  the imported `@coding-adventures/sir-runtime-symbolic` package, bound as
  `__SirSym` (gated by either feature, so a purely-numeric module never
  gains the dependency). `x /. a -> b` emits
  `__SirSym.unwrap(__SirSym.replaceAll(__SirSym.sym("x"), [__SirSym.rule(__SirSym.sym("a"), __SirSym.sym("b"))]))`.
- `Rationals` (shared with SIR22) — accepted only for `SymRational`
  (`__SirSym.rational(numer, denom)`); no other construct in this backend
  triggers it yet.
- `NDArrays` / `MatrixOps` / `ArrayColumnMajor` (SIR22) — a compiled
  MATLAB/Octave/APL program's array/matrix nodes — the base cut
  (`ArrayLit`/`Range`/`MatMul`/`ElementwiseOp`/`Transpose`/`IndexGet`/
  `IndexSet`) AND the "APL addendum" (`Reduce`/`Scan`/`OuterProduct`/
  `Shape`/`Reshape`/`IndexGenerator`/`IndexOf`/`Ravel`/`Catenate`) — both
  construct/consume a real `NDArray` value at runtime via the imported
  `@coding-adventures/sir-runtime-array` package, bound as `__SirArray`
  (gated by any of the three features, so a purely-symbolic or purely-OOP
  module never gains the dependency). `A * A` (matrix product) emits
  `__SirArray.matmul(A, A)`; APL's `+/A` (reduce) emits
  `__SirArray.reduce("Add", A)`.
- `LoopControl` (SIR16 addendum, task #63) — `Stmt::Break`/`Stmt::Continue`
  emit bare native `break;`/`continue;` (`While`/`ForRange`/`ForEach`
  already emit real inline loops with no closure boundary in the way, so
  this is a trivial 1:1 emission). The one real wrinkle: a bare `if` used
  as a *statement* (`Stmt::ExprStmt{Expr::If{..}}`) is special-cased in
  `emit_stmt` to emit a native `if (...) { … } else { … }` rather than
  falling through to `Expr::If`'s generic value-position ternary+IIFE
  codegen — `break`/`continue` cannot cross that IIFE's own function
  boundary, and `if (cond) { break; }` is the single most common way
  source code uses either statement at all. Mirrors
  `semantic-ir-to-javascript`'s own identically-shaped fix (task #62).
- `ConsoleIO` (SIR28) — `__sys_write__("stdout"|"stderr",
  "none"|"per_value"|"once", unpackArrays, ...values)` emits
  `__sir_rt.write(...)`, where `__sir_rt` is the runtime the module creates
  from `process.stdout`/`process.stderr` at its top. It is a plain pass-through
  (no compile-time literal extraction, unlike the C/Go/Rust backends): the runtime branches on the
  `stream`/`terminator` strings at call time. That `write` is now the ONLY console-output
  primitive the backend emits; bare `"print"`/`"puts"` `BuiltinCall`s and
  the `print`/`puts` functions that used to implement them were removed
  once every frontend finished migrating to `__sys_write__` (SIR28 §7) —
  see [SIR28](../../../specs/SIR28-syscall-primitives.md).

It **rejects**:

- `TailCalls` — JS does not guarantee TCO.
- `Intrinsics` — the v0 backend accepts no intrinsics by name.

## Output shape

```ts
// Generated by semantic-ir-to-typescript v0.1 from SIR module `<name>`.
// Source language: <metadata.source_language>
// Do not edit by hand.

namespace __Sir { /* inlined runtime ~110 lines */ }

let <global>: __Sir.Val = __Sir.NIL;

function <name>(/* params */): __Sir.Val { ... }

_init();
const __sir_result: __Sir.Val = main();
void __sir_result;
```

The runtime block is always emitted (dead-code elimination is the
consumer's problem — `esbuild --minify` works fine).

## Tests

`cargo test -p semantic-ir-to-typescript`

Covers per-node lowering, sanitisation of non-TS-safe identifiers,
deterministic output, and end-to-end pipelines starting from Twig
source via `twig-to-semantic-ir`.

## Related crates

- [`semantic-ir`](../semantic-ir/) — the IR itself
- [`twig-to-semantic-ir`](../twig-to-semantic-ir/) — first frontend
