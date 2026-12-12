# VER33f — ADL-004a.7d private `Option.beqBy` preparation

**Status:** Bounded preparation specification only. This document specifies an ephemeral,
test-only definition and equation checks against the exact B7 prefix. It does not approve a
stable prelude artifact, API, CLI, pin, signature, or G4 result.

## 1. Exact declaration and ABI

Let B7 be the exact ordered base specified in VER33 §5.2's private `.7a` contract:

1. `prelude.pif`
2. `adl-core.pif`
3. `adl-nat.pif`
4. `adl-int.pif`
5. `adl-int-additive.pif`
6. `adl-int-multiplicative.pif`
7. `adl-order.pif`

The in-memory producer may emit exactly this definition and the four equations in §2:

```text
Adl.Option.beqBy.{u} {A : Sort (succ u)}
    (ca : A → A → Bool) (left right : Option.{u} A) : Bool :=
  Option.rec.{1,u} A (fun (_ : Option.{u} A) => Bool)
    (Option.rec.{1,u} A (fun (_ : Option.{u} A) => Bool)
      Bool.true (fun (_ : A) => Bool.false) right)
    (fun (x : A) =>
      Option.rec.{1,u} A (fun (_ : Option.{u} A) => Bool)
        Bool.false (fun (y : A) => ca x y) right)
    left
```

The public telescope has one universe parameter `u`, an implicit `{A : Sort (succ u)}`
(equivalently, `{A : Type u}`), and explicit
arguments `ca`, `left`, and `right` in that order. The comparator is applied to the left
payload before the right payload. Both Option operands are bound before the nested recursors;
the body uses the prelude's native `Option.rec` at levels `[1, u]`, with `Bool` as the motive
result type. Raw PIF applications supply `A` as the first term argument, even though the
surface binder is implicit. The raw declaration metadata is part of the ABI: require the `A`
binder to be `Implicit` and the three value arguments to be explicit/default. All displayed
minor-case payload binders in the body are `Default` as well.

## 2. Immediate equations

The transient output declares the following four theorem constants, in this order. Each has
the same single universe parameter `u`, implicit `{A : Sort (succ u)}`, then an explicit `ca` before
any payload binders. Payload binders are explicit and ordered left-to-right.

```text
Adl.Option.beqBy_none_none.{u} {A : Sort (succ u)}
    (ca : A → A → Bool) :
    Eq.{1} Bool
      (Adl.Option.beqBy.{u} A ca (Option.none.{u} A) (Option.none.{u} A))
      Bool.true

Adl.Option.beqBy_none_some.{u} {A : Sort (succ u)}
    (ca : A → A → Bool) (y : A) :
    Eq.{1} Bool
      (Adl.Option.beqBy.{u} A ca (Option.none.{u} A) (Option.some.{u} A y))
      Bool.false

Adl.Option.beqBy_some_none.{u} {A : Sort (succ u)}
    (ca : A → A → Bool) (x : A) :
    Eq.{1} Bool
      (Adl.Option.beqBy.{u} A ca (Option.some.{u} A x) (Option.none.{u} A))
      Bool.false

Adl.Option.beqBy_some_some.{u} {A : Sort (succ u)}
    (ca : A → A → Bool) (x : A) (y : A) :
    Eq.{1} Bool
      (Adl.Option.beqBy.{u} A ca (Option.some.{u} A x) (Option.some.{u} A y))
      (ca x y)
```

Each equation proof abstracts over its displayed telescope and closes by raw
`@Eq.refl.{1} Bool rhs` after kernel reduction. No premise or property is assumed of `ca`;
these are defining equations, not a reflection theorem for every comparator. The transient
declaration inventory is exactly one definition and these four theorems.

## 3. Independent checks

The producer reads the seven B7 files in order and emits the transient file in memory with
exactly their seven digests as imports. It writes no file and changes no fixture bytes. Read
the transient output through the ordinary PIF reader/kernel path, requiring the exact ordered
imports and declarations and empty transitive axiom footprints. Then pass its returned
environment/declarations to `check_reviewed_file` for the independent standard printer check.
A separate `ProofSide` expected-type file imports all eight preceding files (B7
plus the transient output). Construct its expected function type and all four universal
equation types independently, then typecheck values that refer to the actual imported
`Adl.Option.beqBy` and theorem constants; do not derive expected types from the producer.

Inspect the raw declaration telescopes and universe-parameter names as well as kernel
acceptance: `A` is implicit; `ca`, `left`, `right`, and theorem payloads are `Default`
(explicit). Kernel definitional equality alone cannot detect changes to implicit/explicit
binder metadata. Include these separately typed universe cases:

- At `u = 0`, `A = Nat`, and `ca = Adl.Nat.beq`, require
  `beqBy (some 0) (some 0) = true`.
- At `u = 1`, `A = Type 0`, with `Bool` payloads and
  `ca = fun (_ _ : Type 0) => Bool.false`, require
  `beqBy (@Option.some.{1} (Type 0) Bool)
    (@Option.some.{1} (Type 0) Bool) = false`.

The second case exercises the recursor at a higher payload universe than `Option Bool`.

Ground checks use `A = Bool` and the asymmetric, non-reflexive comparator
`fun x y => Pif.and x (Pif.not y)`: require `none/none = true`, `none/some false = false`,
`some true/none = false`, `some true/some false = true`, `some false/some true = false`, and
`some true/some true = false`. These cases pin constructor order, left/right payload order,
and that the helper makes no unjustified reflexivity or symmetry assumption about its
comparator. A forged equation (for example, `none/none = false` or reversed payload order in
the final equation) must be rejected by the kernel. Wrong-length, shortened, or reordered B7
prefixes must be refused.

## 4. Boundary with the eventual prelude and reflection obligations

The proposed six-member core-support companion remains unapproved. This preparation does not
add to or freeze that inventory; a separate amendment must enumerate and approve its exact
members in both the main specification and the backlog before implementation relies on that
boundary. It creates no stable PIF, helper API, CLI mode, pin, allow-list entry, signature,
Claim, or G4 evidence.

`Adl.Option.beqBy` accepts an arbitrary comparator. It establishes only the four equations
above. The conditional reflection property for `Option` belongs to ADL-008a and may be
established only under the needed reflection assumptions for the concrete derived comparator;
each such comparator retains its own G4 obligation. No general `Option.beq_spec`, comparator
law, or model-level reflection claim is introduced here.
