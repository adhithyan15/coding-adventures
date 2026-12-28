# twig-type-checker

Static type checker for the Twig language (TW05-B + TW05-C + TW06b).

## What it does

Walks a parsed Twig `Program`, builds a type environment from all top-level
declarations, infers a base [`TwigKind`] for every expression, and reports
violations as `TypeErrorDiagnostic` spans.

**TW05-C (LANG53)** extends TW05-B with refinement-type checking:
call-site proof obligations for annotated parameters (`(Int 0 128)`,
`(Member int …)`) and flow-sensitive narrowing from `if`-guards.

**TW06b** checks explicit function return annotations against the final body
expression. It proves integer literals and same-frame parameter identities
with compatible range or membership annotations. Known kind mismatches are
unsafe; calls and unsupported expressions are unknown. Strict mode refuses
unsafe and unknown outcomes, lenient mode diagnoses only known unsafe results,
and `any` opts out.

`tests/return_warrant_binding.rs` checks both Warrant policy models, all 18
admitted mode/opt-out/outcome encodings, and refusal of the other 14 encodings.
It binds finite literal, parameter-range, membership, opaque and kind-mismatch
cases to real parser/checker records in all three modes. Same-record wrong-input
and parsed constant-true model controls test the binding. This evaluator-based
contract does not generate an implementation or prove arbitrary Twig programs.

## Checks performed

| Check | Example error |
|-------|--------------|
| Unresolved variable | `unresolved variable 'foo'` |
| Call arity | `arity error: 'f' expects 1 argument, got 2` |
| Non-exhaustive match | `non-exhaustive match on union 'Expr': unmatched variants: 'NameRef'` |
| Refinement violation (TW05-C) | `refinement error: argument 0 to 'ascii-info' violates annotation: value 200 violates (Int 0 128)` |
| Refinement unknown in strict mode | `refinement error: argument 0 to 'ascii-info' cannot be proven to satisfy annotation (strict mode)` |
| Direct-call base-kind mismatch (LANG86) | `type mismatch in call to 'needs-int': argument 1 has kind Bool, expected Int` |
| Unknown actual at concrete direct formal | Strict error / lenient warning (`Any` actual is unresolved at the checked boundary) |

LANG86 checks direct named calls to same-program top-level functions. Explicit
`Any` and unannotated formals opt out; a concrete formal with an `Any` actual
uses the strict/lenient boundary policy in LANG49. Refined formals continue to
use only the TW05-C proof checker. A `fn` formal checks only that the actual is
a function value; it does not check higher-order argument or return signatures.
Imported/indirect calls and function return kinds are outside this increment.

## Typed modes

The `(typed …)` clause in a `(module …)` declaration controls enforcement:

| Clause | Behaviour |
|--------|-----------|
| `(typed off)` or absent | Skip type checking — zero overhead |
| `(typed lenient)` | Check; errors are warnings; `ok: true` always |
| `(typed strict)` | Check; any error → `ok: false` |

## Quick start

```rust
use twig_type_checker::type_check;

// Parse + check in one call.
let result = type_check("(define (f x) x) (f 1)").unwrap();
assert!(result.ok);
assert!(result.errors.is_empty());

// Wrong arity (in a (typed strict) module).
let bad = type_check(
    "(module m (typed strict)) (define (f x) x) (f 1 2)"
).unwrap();
assert!(!bad.ok);
assert!(bad.errors[0].message.contains("arity error"));
```

## Pipeline position

```
twig-parser → twig-type-checker → twig-ir-compiler
```

`twig-ir-compiler` calls this crate's `check_program` before emitting IIR
when the module declares `(typed lenient|strict)`.

## TwigKind

| Kind | Maps from |
|------|-----------|
| `Int` | integer literals, `int`, unrefined int annotations |
| `RefinedInt(Predicate)` | `(Int lo hi)`, `(Member int v…)` annotations; narrowed by `if`-guards |
| `Bool` | `#t` / `#f`, `bool` |
| `Nil` | `nil` |
| `Symbol` | quoted symbols `'foo` |
| `Str` | `String` type annotation |
| `List` | `List` annotation |
| `Record(name)` | declared `(record Name …)` |
| `Union(name)` | declared `(union Name …)` |
| `Function { arity }` | `(lambda …)`, `(define (f …) …)` |
| `Any` | unannotated / widened |

`RefinedInt` is a subtype of `Int`: `RefinedInt(p) ⊆ Int ⊆ Any`.

## Flow-sensitive narrowing (TW05-C)

Inside `if`-branches, variables are narrowed by the guard:

```scheme
(define (ascii-info (x : (Int 0 128))) x)

(define (process (n : int))
  (if (< n 128)
    ;; true branch: n narrowed to RefinedInt(n < 128) → ascii-info call proven safe
    (ascii-info n)
    ;; false branch: exact atomic complement n >= 128 → ascii-info would error
    0))
```

Combining guards with `and`:

```scheme
(if (and (>= n 0) (< n 128))
  (ascii-info n)   ; n ∈ [0, 128) proven safe
  0)
```

False-branch facts are derived separately from true-branch facts. For a
compound guard such as `(and (< x 128) (< y 128))`, the initial Twig analysis
does not narrow either variable in the false branch: either conjunct could be
the one that failed. A direct comparison and nested `not` may narrow where
their branch consequences are independently established. Opaque, malformed,
shadowed or effectful guards remain conservative.

A guard narrows only through the **builtin** comparisons and `not`
(#18438). A user definition shadows a builtin of the same name, as in the
IR compiler: a top-level `define`, a record or union name, an imported
definition, or a parameter or `let` binding. After `(define (< a b) #t)`,
`(< n 128)` calls that function. It may be true for `n = 500`, so it
narrows nothing and the call is not proven safe:

```scheme
(define (< a b) #t)
(define (process (n : int))
  (if (< n 128) (ascii-info n) 0))   ; strict: refinement error (unproven)
```

`TypeEnv::resolves_to_builtin(name)` answers "is this still the builtin?".
`and` and `or` are special forms, not bindings: a user `and` neither stops
`(and …)` from narrowing nor gets its arity checked against `(and a b c)`.
`extract_module_exports` leaves out a builtin a module re-exports without
defining it, so an importer does not take it for a shadowing definition.

## Finite parsed-guard Warrant binding (TW06c)

`tests/guard_warrant_binding.rs` parses 242 explicitly listed builtin integer
guard fixtures, verifies their AST/formal annotations, and uses the production
true/false fact extractors with name-resolution metadata built by the actual
checker for that parsed program. It enumerates every pair of values in `-3..=3` and
independently interprets the guard and each actual returned predicate. The
unchanged `twig-refinement-branch-consequence.warrant` model evaluates the
branch-implies-fact obligation using a declared canonical Boolean embedding.

The harness checks 435 branch/fact records and 21,315 model evaluations, with
7,545 fact evaluations on a taken branch. Empty conservative fact sets remain
explicit. Separate complete-source checker controls exercise valid refined
sinks and false-conjunction, builtin-shadowing and opaque-child refusal. The
model truth table, wrong-input and parsed constant-true controls keep an
independently false consequence observation fixed.

See [TW06c](../../../specs/TW06c-parsed-guard-fact-warrant-binding.md) for the
exact finite domain, model-input relation and limits. This is test-only binding
to the existing model, not a production Warrant proof API, unbounded soundness,
new accepted syntax, source/branch coverage or release qualification.

## Notes

- Pure: no I/O, no FFI, no unsafe.
- Deps (TW05-B): `twig-parser`, `type-checker-protocol`.
- Deps (TW05-C, added by LANG53): `lang-refined-types`, `lang-refinement-checker`.
