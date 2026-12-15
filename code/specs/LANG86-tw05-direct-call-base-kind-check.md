# LANG86 — TW05 direct-call base-kind checking

## Status

**Proposed**

Depends on: LANG49 (TW05-B base kinds), LANG53/LANG54 (TW05-C refinement
checking). LANG71 is not a prerequisite because imported calls remain out of scope.

## Purpose

TW05-C records refined parameter annotations and checks their call-site
obligations. Plain base annotations such as `int` and `bool` currently do not
carry corresponding parameter metadata into the call checker. As a result, a
known boolean argument can reach a same-module function declared with an
integer parameter without a base-kind diagnostic.

This increment specifies the narrow same-module direct-call boundary needed
to reject a *known, incompatible* argument kind while retaining TW05's
gradual behavior for unknown values.

## Contract

For an enabled typed module (`lenient` or `strict`), when a call's callee is a
direct variable reference that resolves to a top-level function declared in
the same program, the checker compares each statically known argument base
kind with its corresponding non-refined parameter annotation. A definite
incompatibility produces a type diagnostic. Strict compilation rejects the
program; lenient mode reports the diagnostic as a warning according to the
existing mode contract. `(typed off)` continues to skip type checking.

`RefinedInt` is compatible with the base annotation `int`, because it is an
integer subtype. A parameter with an existing TW05-C/LANG53/LANG54
proof-backed refinement is governed by that proof obligation alone; this
increment must not emit a second base-kind error for that parameter. If an
opaque type alias resolves to a refined integer but has no registered proof
obligation, the increment checks its `Int` base kind only; it does not claim
to prove the alias's range predicate. An explicit `fn` formal accepts a statically known `Function` value by base
kind; the annotation does not carry a function signature. This rule does not
check a later call through that parameter. The existing arity check remains
for the named direct callee only; indirect and higher-order calls are outside
scope.

An unannotated parameter or an explicit `Any` parameter opts out of this
base-kind comparison. A statically unknown actual (`Any`) at a non-`Any`,
non-refined formal is a checked boundary under LANG49: strict mode reports an
error, and lenient mode reports a warning while retaining `ok: true`. This is
different from an explicit `Any` formal, which opts out under a formal-call
policy newly specified by LANG86. For a proof-backed refined formal, the
existing LANG53 protocol remains the sole checker: strict `Unknown` is an
error and lenient `Unknown` remains silent. No base-kind warning or error is
added for that same refined formal. Reporting an `Any` actual at a concrete
plain formal is a deliberate tightening from the frozen 72de implementation,
which accepted all `Any` actuals; LANG49's checked-boundary rule governs this
new direct-call boundary. This contract is
limited to these direct-call boundaries; it does not claim strict-mode closure
for all Twig expressions. An alias resolves according to the existing
`TypeEnv` state when pass 1 collects the function; if an alias is not yet
registered, the current checker widens it to `Any`. This increment does not
claim to resolve forward aliases or to make them checked boundaries.

Parameter expectations are attached to the resolved function declaration,
not merely to a global spelling. A parameter, `let`, or lambda binding that
shadows a top-level function name must not inherit that function's parameter
annotations. Replacing a top-level function binding with a generated record or
union type, constructor, predicate, or accessor also invalidates both its
base-kind and refinement parameter metadata. Existing arity checking,
builtin/special-form resolution, and lexical lookup behavior remain intact.

## Scope limits

This increment checks only direct named calls to same-program top-level
functions. It does not claim to check imported calls, higher-order or
indirect calls, function return kinds, inferred body/return contracts, or
every runtime value. Those boundaries remain separate work. This is a
checker-boundary improvement, not a proof of full Twig type soundness.

## Acceptance cases

- A known `bool` argument to an `int` formal, and a known `int` argument to a
  `bool` formal, receive a diagnostic in typed mode.
- A known `int` argument to an `int` formal, and a known `bool` argument to a
  `bool` formal, remain accepted.
- An integer literal or a refined integer value may be passed to a base `int`
  formal.
- Existing refined-formal behavior remains the sole call-site check for
  refined parameters.
- Explicit `Any` and unannotated formals opt out, including for an `Any`
  actual. An `Any` actual at a concrete plain formal diagnoses in strict and
  lenient modes (strict rejects; lenient retains `ok: true`); at a proof-backed
  refined formal it follows LANG53's strict-error / lenient-silent `Unknown`
  behavior without a second base-kind diagnostic.
- Function arity diagnostics remain effective.
- Lexical shadowing, builtin/special-form dispatch, and function identity do
  not acquire stale parameter contracts from a same-named top-level function.
- Every global replacement invalidates metadata by resolved binding lifecycle:
  record/union type names, generated constructors, predicates and accessors,
  ordinary values and later function redefinitions. A later function binding
  installs only its own metadata. Include collisions where an `Any`-kind
  generated predicate/accessor is later reused as a union constructor.
- Strict and lenient diagnostics follow their existing compilation policy;
  off mode remains unchecked.
