# VER33b — Warrant/WIR ABI and Refinement

**Status:** Draft, spec only, pending the VER33 owner review. This document defines the
ADL-020.1 semantic contract only. It does not define a certificate wire format, emit a
certificate, or claim that any implementation or proof exists. The companion ADL-020.2
work remains responsible for any full certificate serialization.

**Parent:** [VER33](VER33-warrant-algorithm-definition-language.md), especially §§4.8,
5.5 and 8.1–8.3. This specification supplies the typed ADL-WIR observation and the
meaning of `Refines` named there. [VER-BACKLOG.d/warrant-adl.md](VER-BACKLOG.d/warrant-adl.md)
tracks delivery. The package-claim and full source-type boundary in the named VER33a
follow-up remains pending; this document does not pre-empt it.

**Depends on:** [VER25](VER25-wir-core-interpreter.md) for WIR statuses and execution,
[VER25b](VER25b-rust-to-wir-frontend.md) for the existing Rust-to-WIR front end,
[VER32](VER32-proof-interchange-format.md) for signed PIF base and proof-side rules, and
[VER11a](VER11a-lean4-proof-kernel.md) §§6–7, 10–11 for the kernel-checked `run`,
termination and measure obligations.

## 1. Scope and boundary

ADL-020.1 fixes the semantics shared by the Warrant model, a typed ABI descriptor, and a
WIR execution. It answers which WIR terminal observations represent a given model value,
and what it means for a lifted WIR program to refine a model over the target function's
actual parameter domain.

It does not invent a completed certificate schema, a new proof kernel rule, a Rust source
semantics, or source-lowering evidence. The verdict about source text remains dependent on
the whole-unit parser, export-map and build-profile requirements of VER33 §8.1 and the
source-side work named VER33a. The existing WIR front end alone supports WIR-level
statements only.

The contract is deliberately total and fail-closed. An ABI mismatch, unsupported type,
missing trap identity, nondeterministic behavior, absent checked measure theorem, or
uninterpretable status makes the refinement goal false or inadmissible. It never removes
inputs from the quantified source domain.

## 2. Typed vocabulary

For checked descriptor `B`, let `R_B` be its model result type, `W_B` its host return type,
and `A_B` its model argument tuple. WIR program `P` and selected entry `e` have a parameter
tuple `Params(P,e)` in the checked signature. `B` binds the exact `P`, `e`, signature, model,
profile set and WIR artifact; it selects `embed_B : Params(P,e) → A_B`. Source parameters
`SourceParams(S,e)` become available only after reviewed source semantics proves their link
to `(P,e)`; a descriptor cannot assert source types by itself.

The ABI encoder is a partial typed function:

```text
enc_B : R_B → Option W_B
```

`Some w` means the value has exactly the declared ABI representation. `None` means it
cannot be represented. Encoders inspect exact constructors, widths, signs, and ranges;
they do not truncate, wrap, saturate, coerce through text, or discard fields.

The observation domain is VER25's `Status` (`ret w`, `trap t`, `stuck ub`, `running`). A trap
identity `t` includes its static site and reviewed identity. Resource counters and
diagnostic text require separate goals.

## 3. Exact terminal matching

`Matches_B` is a total relation from model results and WIR statuses to propositions:

```text
Matches_B : R_B → Status → Prop
```

For an ordinary ABI return (the default, including native `Option` and `Result` return
values):

```text
Matches_B(r, ret w)  ↔  enc_B(r) = Some(w)
Matches_B(r, s)       ↔  False       when s is not ret w
```

Thus a model `None` or `Err(e)` returned as a native value is encoded as the corresponding
host constructor. It is not reinterpreted as a trap. `Bool` stays `Bool` under the
`int-by-value` embedding; converting a Boolean return to an integer requires a separately
named canonical ABI rule. There is no implicit Bool-to-integer rule.

An explicitly declared `panic_to_error` descriptor is the only exception to ordinary
return matching. In this first slice it applies only to an *outermost* `Result<T,E>` whose
error type has exactly one declared constructor (`|E| = 1`), and gives a finite set of
approved trap identities for that sole constructor. Multiple-error `panic_to_error`
descriptors are refused until separately specified:

```text
Approved_B : E → Finset TrapIdentity
Matches_B(Ok(v),  ret w)  ↔  enc_payload_B(v) = Some(w)
Matches_B(Err(e), trap t) ↔  t ∈ Approved_B(e)
```

All other pairs are false, including `Ok(v)` with a trap, `Err(e)` with a return, a trap
not in `Approved_B(e)`, `running`, and `stuck`. The exception does not recurse into `T`,
`E`, `Option`, or nested `Result` values: any nested `None` or `Err` inside a successful
payload is an ordinary value and is encoded by its declared constructors.

`enc_payload_B` is partial under the same exactness rules as `enc_B`. A model `Ok(256)`
whose payload is host `u8` therefore matches neither `ret 0` nor any trap. It is an ABI
mismatch, not an error value.

## 4. Approved panic identities

`Approved_B(e)` must be finite and fixed by the reviewed descriptor. Each member identifies
a statically resolved panic or exception site and its fixed message context, bound to the
artifact digest, profile, export, function, and model error constructor. Static format
substitutions are permitted only where the source semantics proves each substituted value;
the descriptor cannot accept arbitrary run-time text.

No wildcard, prefix, regex, empty set, or message-only match is valid. Same-message sites
remain distinct unless the descriptor explicitly maps both to one model error. Unrelated,
generated bounds, overflow, `unwrap`, or unbound assertion traps are never approved by
similar text.

For the current gates, `validate_bit` has one physical `assert!` site. Its fixed `a` and
`b` validation contexts are distinct call-context identities with the corresponding static
message forms; these are the only proposed `INVALID_INPUT` identities. VER33 §4.8 records
the finite messages. This is a descriptor fact to validate, not a license to match
arbitrary runtime text. The current `lower.rs` generic “assertion failed” representation
has no site identity, so a WIR-only result from it cannot claim a trap-to-error link.

A WIR-only trap witness binds at least the program digest, function, block, terminator,
and trap reason/site. It establishes a property of that WIR artifact alone. It does not
prove which source assertion lowered to the terminator or that the source's message is
static; those are source-lowering obligations, and remain open for the existing front end.

## 5. Refinement over the complete target domain

For a deterministic WIR program `P`, selected export/entry `e`, model function `m`, and
checked descriptor `B` bound to that same program and entry, WIR-level refinement is:

```text
Refines_B(P, e, m) :=
  ∀ p : Params(P,e), ∃ n : Nat,
    Matches_B(m(embed_B(p)), (run n P (canonicalEntry(P, e, p))).status)
```

`Params(P,e)` comes from the exact WIR entry signature, not the descriptor.
`canonicalEntry(P,e,p)` supplies that entry state with exactly `p`, not a caller-selected
state that can hide parameters. This predicate quantifies over WIR parameters only; by
itself it makes no claim about source types.

The WIR embedding is total over `Params(P,e)`. A source theorem must quantify over every
`SourceParams(S,e)` value and prove the reviewed semantics maps that whole domain to this
entry. Neither link may narrow, filter, downcast, wrap, or silently select representable
inputs. A host `u16` or `int` embedded into model `U8` fails at 256 unless the checked
source signature is narrower; the binding's Warrant type shrinks neither domain.

`∃ n` makes execution step-bounded per input, while requiring an actual matching terminal
status. It is not a fuel-exhaustion success case: if `run n` remains `running`, the
conjunct is false. `stuck`, undefined behavior, and unrelated traps never witness the
existential. A diagnostic that a resource budget was exhausted is not an observation and
cannot be turned into a semantic error or termination witness.

K0 refinement requires the target behavior to be deterministic for fixed arguments and
profile. If the selected subset admits nondeterminism, observable effects, ambient state,
or a caller-controlled environment that the descriptor does not model, the refinement is
refused. A later explicit effect or trace semantics requires its own reviewed definition;
this document does not erase those behaviors by observing only a convenient return value.

## 6. Source equivalence is a stronger link

A source-equivalence goal requires kernel-side semantics for the full artifact and unit,
export map, supported profiles, and actual source types. For every supported profile and
every `SourceParams(S,e)` value, it proves that the source export maps to the bound `(P,e)`
and satisfies `Refines_B` without shrinking the domain.

Matching function text or a matching function name is insufficient. Changing the crate or
artifact digest, selected export, source signature, or build profile invalidates the
source-side evidence even if the function body is byte-for-byte unchanged. A source-level
goal may not silently replace a `u16` or `int` argument with `U8`, or report the narrower
Warrant model domain as the quantified domain.

For A3-WIR evidence, the source-to-WIR step remains unproved. A WIR-only `Refines_B` result
must be labeled as WIR-level and bound to the exact WIR program digest. It must not be
presented as source equivalence or as proof that the front end lowered a particular source
trap site. See VER25b and VER33 §8.2.

## 7. Measure models and fuel

A model function whose meaning depends on measured recursion is admissible as a consumed
model only when the exact `.total` and `.mono` theorems for that function have both been
kernel-checked in the compatible signed base for the goal. This condition applies
transitively to every measure-defined function in the consumed model's dependency
footprint. A caller may not rely on a transitive measure model merely because another
function's theorem was checked.

The proof must bind the exact model definition, measure expression, generated fuel
function, and theorem types. A theorem with the right name but the wrong model digest,
measure, fuel function, or type does not discharge the condition. The `.total` theorem
establishes that the selected measure fuel yields `some v`; `.mono` establishes that more
fuel preserves that result. Both are required to interpret the model as a value rather
than an optional, fuel-dependent computation.

Fuel exhaustion is represented as `None` by VER33 §5.5 and remains distinct from every
model result, including `Err(e)`, `None` as a nested payload, and any approved panic. A
checker must not supply a default, treat an exhausted diagnostic budget as semantic
termination, or reinterpret `None` from `f_fuel` as a declared model-level error.

Auxiliary checks cannot bootstrap the theorems they are meant to justify. In particular,
`.total` cannot be accepted using a goal that already consumes the same measure-defined
function as if totality were established, and `.mono` cannot establish `.total` by an
unregistered side condition. Each theorem's proof must be kernel-checked against the same
compatible signed base as the consuming goal, with the exact expected theorem type,
model/fuel definition, and dependency footprint. The theorem proof may live in a VER32 E7
proof-side file; E7 still forbids that file from declaring a constant occurring in a
signed goal or changing the signed base. Thus proof-side lemmas may establish the required
theorem, but cannot replace the meaning of the goal or the checked base. This section does
not alter VER33's current delivery gate status for those obligations.

## 8. Required acceptance and refusal cases

An implementation of this contract must distinguish each row below. Positive rows are
semantic acceptance conditions; negative rows must fail closed.

| Case | Required result |
|---|---|
| `nand_gate(1,1) = Ok(0)` from the model's `Result<Int,GateError>` to declared integer ABI return `0` | Accept the exact integer encoding; do not reinterpret the model's `Result` as a Boolean. |
| A `Bool` model value under a declared Bool ABI | Accept only exact Bool encoding; conversion to integer needs a named canonical ABI rule. |
| `nand_gate(...)=Err(INVALID_INPUT)` at the approved `validate_bit` `a` or `b` call context | Accept only when the descriptor binds that exact artifact, profile, export, static call-context identity, and message. |
| `Ok(None)` or `Ok(Err(e))` with an outer `panic_to_error` and nested payload | Encode `None` / `Err(e)` as payload constructors; never as a panic. |
| Model `Ok(256)` with host `u8` payload | Reject both `ret 0` truncation and trap matching. |
| Same message at a different site, or generic wildcard/prefix message rule | Reject absent an explicit, site-specific checked binding. |
| `running`, `stuck`, UB, unrelated/generated trap, or budget exhaustion | Never accept as a return, declared error, or termination witness. |
| Host `u16` / `int` value 256 narrowed to model `U8` | Refinement fails over the full target domain; no downcast or subset claim. |
| Measure dependency with `.total` only, `.mono` only, wrong theorem type, or a fuel default | Refuse the consumed model or fail the goal. |
| Same function text under different crate/artifact, export, or profile | Source evidence does not transfer; re-establish the whole source link. |
| Unsigned fixture, other signed base, ABI descriptor, or subject artifact | Cannot authenticate or compose as evidence for the selected signed subject. |

The NAND positive cases above describe ABI matching only; they do not assert that any
current NAND source has a completed certificate or source-level link. VER32's E1–E8 signed
base and proof-side rules remain authoritative for identity, signatures and proof
composition.

## 9. Evidence and compatibility limits

All evidence is scoped by exact identities: model digest, descriptor digest, WIR program
digest, selected function and profile, and—at source level—whole artifact and export-map
digest. A change to any such input requires a new check. A test fixture or unsigned
manifest may exercise the acceptance table but cannot satisfy the signed evidence chain.

This specification preserves VER33's pure K0 models and the existing test-only A0/A1
routes. It adds no requirement to regenerate code and does not upgrade a rung by itself.
A3-WIR remains limited by open WIR semantics/lowering ids; source-level equivalence remains
blocked until its source grammar, whole-unit and typed-domain evidence is delivered.

No certificate fields, canonical byte encoding, signature payload, status enum extension,
or ADL grammar production is defined here. ADL-020.2 may specify how certificates carry
these already-defined bindings, subject to VER32's exact signed bytes and the independent
review of any new serialization.
