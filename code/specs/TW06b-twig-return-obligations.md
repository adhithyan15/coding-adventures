# TW06b — Bounded Twig Return Obligations

## Status

Proposed. Builds on LANG48 typed syntax and LANG49 base checking. This increment
uses the existing return annotation retained by the parser and enforces it at
the function boundary.

## Contract

For a function with an explicit return annotation, the checker examines only
the final expression in its body. The bounded evaluator recognizes integer
and boolean literals, a same-frame parameter whose declared annotation
establishes the required fact, and a pure literal prefix followed by the final
expression. It does not infer through calls, higher-order functions, imports,
or result propagation.

`any` in lowercase explicitly opts out. Uppercase `Any` and other opaque
annotations are Unknown. A result is Safe when its known value or kind
satisfies the annotation, Unsafe when it is known not to satisfy it, and
Unknown when this bounded evaluator cannot decide.

| Mode | Safe | Unsafe | Unknown |
|---|---|---|---|
| Off | skip | skip | skip |
| Lenient | accept | emit diagnostic, remain ok | silent, remain ok |
| Strict | accept | diagnostic and refusal | diagnostic and refusal |

Base-kind annotations require a compatible known kind. Range and membership
annotations require a known literal in the range/set or a same-frame parameter
whose annotation proves membership. Mismatch is Unsafe. The final expression
is authoritative; earlier body expressions do not determine the return.

## Scope boundaries

This check does not claim interprocedural, import, higher-order, or general
expression inference. It adds no flow-sensitive facts beyond the existing
same-frame parameter annotation. Existing argument refinement checks remain
unchanged.

## Acceptance examples

```scheme
(module m (typed strict))
(define (inside -> (Int 0 128)) 7)       ; accepted
(define (outside -> (Int 0 128)) 200)    ; refused
(define (identity (x : (Int 0 128)) -> (Int 0 128)) x) ; accepted
```

In Lenient mode, `outside` is accepted with a return diagnostic; an unknown
identity result is accepted silently. In Off mode no return obligation runs.

## Warrant models and finite binding

The return decision has two Warrant Bool models, checked before evaluation.
Their shared admitted domain is the 18 tuples in
`{Off, Lenient, Strict} × {ordinary, lowercase-any} × {Safe, Unsafe, Unknown}`.
Encode mode with `is_off` and `is_strict` (both false means Lenient), opt-out
with `is_opt_out`, and outcome with `is_safe` and `is_unsafe` (both false means
Unknown). Simultaneously Off and Strict, or simultaneously Safe and Unsafe,
are invalid encodings: the binding rejects all 14 such inputs among the 32
five-Boolean tuples before either model evaluates. The admission model uses
the first four flags; the diagnostic model also uses `is_unsafe`. Evaluate
both models for all 18 admitted tuples. Opt-out ignores the hypothetical
outcome; it does not claim the underlying expression was proved Safe.

A binding harness must obtain parser and `check_program` observations from
actual source inputs and compare the model decision with that same immutable
observation. Its finite source set covers literal, range, membership, and
known-kind cases, including Safe, Unsafe, and Unknown in all three modes and
case-sensitive `any` handling. Model inference and source checking are
separate observations: a generated decision that merely echoes the observed
answer is not evidence of correct inference. Include wrong-input and constant-
true Warrant-model controls while holding a refused checker observation fixed,
and require both controls to fail comparison. A constant-true control is not a
refutation when the real checker accepts. This finite binding makes no claim about all
Twig expressions or all i64 values.

No syntax is added. The domain is deliberately finite and does not establish a
general all-i64 proof. Existing checker APIs remain the source of actual
program observations; the Warrant model does not replace the checker.

## Diagnostic locations

A return-obligation diagnostic uses the original final expression position supplied
by the parser, including compound expressions and non-integer literals. Unsupported
return evidence remains Unknown; retaining its location does not admit new proof
cases, propagate call results or insert runtime guards.
