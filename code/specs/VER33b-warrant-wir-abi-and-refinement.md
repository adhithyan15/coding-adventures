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

For one checked descriptor `B`, let `R_B` be its model result type, `W_B` its declared host
return type, `A_B` its model argument tuple, and `P_B` its target source parameter tuple.
The descriptor binds these types to one model function, one exported function, one build
profile set, one whole artifact identity, and one canonical embedding
`embed_B : P_B → A_B`.

The ABI encoder is a partial typed function:

```text
enc_B : R_B → Option W_B
```

`Some w` means the value has exactly the declared ABI representation. `None` means it
cannot be represented. Encoders inspect exact constructors, widths, signs, and ranges;
they do not truncate, wrap, saturate, coerce through text, or discard fields.

The observation domain is VER25's `Status`, with terminal returns `ret w`, traps `trap t`,
`stuck ub`, and `running`. A trap identity `t` includes the static trap site and its
reviewed identity. This relation does not observe resource counters or diagnostic text.
Those require separate goals if claimed.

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
return matching. It applies to the *outermost* `Result<T,E>` and gives a finite set of
approved trap identities for each declared error constructor:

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

No wildcard, prefix, regex, empty set, or message-only match is valid. Two source sites
with the same fixed message remain distinct site identities unless the checked descriptor
explicitly maps both sites to the same model error. An unrelated panic, generated bounds
panic, overflow panic, `unwrap`, or assertion without a reviewed site binding is not
approved merely because its text resembles a declared message.

For the current gates, the two `validate_bit` assertion sites and their static `a`/`b`
message contexts are the only proposed `INVALID_INPUT` sites; VER33 §4.8 records the
finite messages. This is a descriptor fact to validate, not a license to match arbitrary
runtime text. The current `lower.rs` generic “assertion failed” representation has no site
identity, so a WIR-only result from it cannot claim a trap-to-error link.

A WIR-only trap witness binds at least the program digest, function, block, terminator,
and trap reason/site. It establishes a property of that WIR artifact alone. It does not
prove which source assertion lowered to the terminator or that the source's message is
static; those are source-lowering obligations, and remain open for the existing front end.

## 5. Refinement over the complete target domain

For a deterministic WIR function `f`, model function `m`, and checked descriptor `B`,
WIR-level refinement is:

```text
Refines_B(f, m) :=
  ∀ p : P_B, ∃ n : Nat,
    Matches_B(m(embed_B(p)), (run n program (canonicalEntry program p)).status)
```

`canonicalEntry` supplies the program's declared entry state with exactly the arguments
`p`; it is not a caller-selected state that can hide parameters. The target domain is every
value of the source function's declared parameter types for the selected export and
profiles. For a source-level goal, those types and the export map come from the reviewed
whole-unit source semantics, as VER33 §8.1 requires.

The canonical embedding is total and preserves the entire source domain. It may not narrow,
filter, downcast, wrap, or silently choose only representable inputs. A host `u16` or
unbounded host `int` embedded into model `U8` fails at 256 unless the actual checked source
signature itself declares the narrower domain. The binding's Warrant input type does not
shrink the source domain.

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

A source-equivalence goal can be claimed only after the kernel-side source semantics has
identified the full artifact, all compilation-unit members, the export map, all supported
build profiles, and actual source parameter and result types. It proves that the source
export has a WIR interpretation under each supported profile and that this interpretation
satisfies `Refines_B` for the same full domain.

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
unregistered side condition. Before a consuming goal is accepted, both checked theorem
declarations must be available in that goal's compatible signed base, with their exact
model and theorem types bound there. Proof-side files may help prove those declarations
under VER32, but cannot silently supply or replace a base declaration. This section does
not alter VER33's current delivery gate status for those obligations.

## 8. Required acceptance and refusal cases

An implementation of this contract must distinguish each row below. Positive rows are
semantic acceptance conditions; negative rows must fail closed.

| Case | Required result |
|---|---|
| NAND Boolean model result to the declared Bool ABI | Accept when the exact encoded value is returned. |
| NAND model `Err(INVALID_INPUT)` at either approved `a` or `b` validation site | Accept only when the descriptor binds that exact artifact, profile, export, site, and fixed message context. |
| `Ok(None)` or `Ok(Err(e))` under an ordinary nested-value ABI | Treat `None` / `Err(e)` as payload constructors; never as a panic. |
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
