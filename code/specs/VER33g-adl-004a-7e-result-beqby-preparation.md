# ADL-004a.7e: private Result comparator preparation

**Status:** standalone proposal for review. This document does not amend VER33 or the ADL
backlog and authorizes no implementation before review.

The proposed helper is `Adl.Result.beqBy` over the native `Pif.Result`. It is a bounded,
test-only in-memory preparation against the exact B7 prefix. It does not choose or publish a
stable core-support artifact and does not implement source comparison.

## Proposed ABI and definition

Before any core-support companion is admitted, a bounded test-only producer may check the
proposed `Adl.Result.beqBy` over the native `Pif.Result` after the exact B7 prefix
`[prelude.pif, adl-core.pif, adl-nat.pif, adl-int.pif, adl-int-additive.pif,
adl-int-multiplicative.pif, adl-order.pif]`. Its complete ABI is:

```text
Adl.Result.beqBy.{u,v}
    {A : Sort (succ u)} {E : Sort (succ v)}
    (ca : A → A → Bool) (ce : E → E → Bool)
    (left right : Pif.Result.{u,v} A E) : Bool
```

The carrier binders `A` and `E` are implicit, in that order. The callbacks `ca`, `ce`, and the
two result values are explicit/default binders, in that order. Each equation preserves exactly
the leading `{A}{E} ca ce` telescope, then replaces the two result-value binders with the
branch-specific constructor payload binders shown for that equation. Raw PIF applications supply
the implicit carrier arguments before the callbacks and values. The two universe parameters are
ordered `[u,v]`; callback and constructor order must not swap their left and right operands.

The body uses the native `Pif.Result.rec.{1,u,v}` with result universe first and constructor
order `ok`, then `err`. In raw PIF form, each recursor call supplies `A`, `E`, a constant
`Bool` motive, the `ok` minor, the `err` minor, and its major value, in that order. Bind `left`
and `right` before the recursors; split first on `left`, then on `right`, with a constant `Bool`
motive at each level. The `ok`/`ok` branch returns `ca left_payload right_payload`; each mixed
`ok`/`err` branch returns `false`; the `err`/`err` branch returns `ce left_error right_error`.
The raw body shape is:

```text
@Pif.Result.rec.{1,u,v} A E (fun _ : Pif.Result.{u,v} A E => Bool)
  (fun x => @Pif.Result.rec.{1,u,v} A E
    (fun _ : Pif.Result.{u,v} A E => Bool)
    (fun y => ca x y) (fun _ => Bool.false) right)
  (fun e => @Pif.Result.rec.{1,u,v} A E
    (fun _ : Pif.Result.{u,v} A E => Bool)
    (fun _ => Bool.false) (fun f => ce e f) right)
  left
```

The `Pif.Result` family has explicit/default `A` and `E` binders; its `ok` and `err` constructors
mark both type parameters implicit. Raw constructor applications in the equations are
`@Pif.Result.ok.{u,v} A E x` and `@Pif.Result.err.{u,v} A E e`, so the wire expression supplies
both explicitly. Each equation proof is `@Eq.refl.{1} Bool rhs` under its displayed telescope.
The definition introduces no axiom, theorem alias, source-lowering rule, or other helper.

The transient declaration inventory is exactly this definition followed by four universal
`Eq.{1} Bool` theorems, in order:

```text
Adl.Result.beqBy_ok_ok.{u,v}
    {A : Type u} {E : Type v} (ca : A → A → Bool) (ce : E → E → Bool)
    (x y : A) : Eq.{1} Bool
      (Adl.Result.beqBy.{u,v} A E ca ce
        (@Pif.Result.ok.{u,v} A E x) (@Pif.Result.ok.{u,v} A E y))
      (ca x y)
Adl.Result.beqBy_ok_err.{u,v}
    {A : Type u} {E : Type v} (ca : A → A → Bool) (ce : E → E → Bool)
    (x : A) (e : E) : Eq.{1} Bool
      (Adl.Result.beqBy.{u,v} A E ca ce
        (@Pif.Result.ok.{u,v} A E x) (@Pif.Result.err.{u,v} A E e))
      Bool.false
Adl.Result.beqBy_err_ok.{u,v}
    {A : Type u} {E : Type v} (ca : A → A → Bool) (ce : E → E → Bool)
    (e : E) (x : A) : Eq.{1} Bool
      (Adl.Result.beqBy.{u,v} A E ca ce
        (@Pif.Result.err.{u,v} A E e) (@Pif.Result.ok.{u,v} A E x))
      Bool.false
Adl.Result.beqBy_err_err.{u,v}
    {A : Type u} {E : Type v} (ca : A → A → Bool) (ce : E → E → Bool)
    (e f : E) : Eq.{1} Bool
      (Adl.Result.beqBy.{u,v} A E ca ce
        (@Pif.Result.err.{u,v} A E e) (@Pif.Result.err.{u,v} A E f))
      (ce e f)
```

Preparation tests independently construct the full definition and theorem types, require levels
`[u,v]`, and inspect the raw PIF binder records: `A` and `E` are implicit; callbacks, result
values, and equation payloads are explicit/default. Do not infer wire visibility from
definitional equality or only from a loaded expression, where binder metadata may be erased.
The producer imports all seven exact B7 digests and emits no goals; a separate `ProofSide` type
check imports all eight loaded files, including that in-memory output. Require the exact five
declaration names and kinds, empty transitive axiom footprints for all four theorems, and the
standard reviewed-file printer/kernel roundtrip. Include a well-typed forged mixed-constructor
equation refused by the kernel, plus wrong-length, empty, missing, and reordered-prefix refusals.

Ground checks use distinct left-sensitive callbacks and exercise all four constructor pairs. For
example, take `A = Bool` (`u = 0`) and `E = Option.{1} (Type 0)` (`v = 1`), use `ca x y = x`,
and use the distinct `ce e f = @Option.rec.{1,1} (Type 0)
(fun _ : Option.{1} (Type 0) => Bool) false (fun (_ : Type 0) => true) e`, which inspects only
the left error payload. Require `ok true`/`ok false` and its reverse to produce true/false; both
mixed constructors to produce false; and `err (@Option.none.{1} (Type 0))` /
`err (@Option.some.{1} (Type 0) Bool)` and its reverse to produce false/true. Also instantiate
the opposite asymmetric universe order with `A = Type 0` (`u = 1`) and `E = Bool` (`v = 0`),
using a constant-false `ca` and `ce x y = Pif.and x (Pif.not y)`; check `ok Bool`/`ok Bool` is
false and `err true`/`err false` is true there, so a swapped level parameter cannot hide behind
equal universes. Additionally, at `A = Bool`, `E = Bool`, use different asymmetric callbacks
`ca x y = Pif.and x (Pif.not y)` and `ce x y = Pif.and y (Pif.not x)` and check both operand
orders under both matching constructors. Preserve the B7 bytes and use the full B7 prefix for
every check.

Because `ca` and `ce` are arbitrary callbacks, the constructor equations do not imply
soundness or completeness for equality of `Pif.Result` payloads. Any later `Result.beq_spec`
claim must state the needed laws for both callbacks and prove the result theorem conditionally;
that reflection work is deferred to ADL-008a. This preparation does not approve the finite
membership of the proposed core-support companion, emit a stable file/API/CLI, add a pin,
allow-list entry, signature, Claim, or G4 result, or implement `Result` comparison in source.
