# VER33b — Warrant/WIR ABI and Refinement

**Status:** Draft, spec only, pending VER33 owner, Astra, and security review. Sections 1–9
define the ADL-020.1 semantic contract. Sections 10–15 define the ADL-020.2 binding and
encoding contract for a verifier-derived, WIR-only v1 report. Source identity requires
ADL-030 and a separately reviewed future report version. Neither slice claims that an
implementation, proof, signature, or release evidence exists; the record does not create a
new signature workflow or certificate trust root.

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

It does not invent a new proof kernel rule, a Rust source semantics, or source-lowering
evidence. Sections 10–15 define a deterministic verifier report projection over the
existing PIF proof and sign-off formats; they do not create another signable object or
trust root. The verdict about source text remains dependent on the whole-unit parser,
export-map, build-profile and shipped-artifact identity requirements of VER33 §8.1 and
ADL-030. The existing WIR front end alone supports WIR-level statements only.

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

ADL-020.2 report v1 specializes this obligation to one fixed profile `q`. The signed,
closed model binding `B` and selected WIR interpretation must identify `q`; `run` is
regenerated from the exact signed WIR semantics in the `adl` role. If a profile selects a
distinct interpretation, that exact selection is bound by `B` and the expected goal; the
report row itself never selects alternate semantics. The verifier regenerates the
profile-specialized `Refines` goal and requires the checked theorem type to equal it. The
report's sole `subject-profile` field echoes that `q`, but does not create
the specialization. If `B` is only a generic multi-profile binding, or the regenerated
goal and checked type do not bind `q`, v1 refuses; each profile needs its own signed and
checked goal. The profile restriction does not shrink the parameter domain in the formula
above.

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
every `SourceParams(S,e)` value, it must establish actual source behavior and its link to
the model. It has one of two routes:

1. For a finite source domain, run the actual selected source export under every supported
   profile and input to a finite terminal observation, and check that observation directly
   against `Matches_B` and the model result.
2. Prove a kernel-checked simulation between source execution and the exact bound WIR
   program/entry `(P,e)`. The simulation must prove source termination for every supported
   profile and input, and preserve the terminal status, exact returned value, or approved
   trap site and fixed context. It must account for divergence and cannot be partial
   correctness that holds only if the source happens to terminate.

The WIR program must also satisfy `Refines_B` over the complete domain. Matching names,
exports and signatures are necessary but insufficient: a changed source branch can leave
them intact while invalidating the source link. Artifact, export, signature or profile
changes invalidate source evidence. No `u16`/`int` to `U8` narrowing or smaller Warrant
domain is allowed.

For A3-WIR evidence, the source-to-WIR step remains unproved. A WIR-only `Refines_B` result
must be labeled as WIR-level and bound to the exact WIR program digest. It must not be
presented as source equivalence or as proof that the front end lowered a particular source
trap site. See VER25b and VER33 §8.2.

## 7. Measure models and fuel

Before a permitted consumer may use a measure-defined function, exact `.total` and `.mono`
proofs are required for every transitive measure dependency, kernel-checked against the
same compatible signed base. Bind each proof to its model digest, measure, fuel function,
expected theorem type and dependency footprint; a matching name is insufficient.

These theorem prerequisites do not change VER33 §4.1: measured recursion remains A2-only,
the first slice refuses calls to a measure model from other models, and this document does
not make measure models eligible for source refinement or recursive callees. `.total` and
`.mono` are prerequisites for later permitted consumers, not new call edges or a removal of
the existing test-generation restrictions.

`.total` proves selected fuel yields `some v`; `.mono` proves more fuel preserves it. Both
are needed to interpret the model as a value rather than a fuel-dependent computation.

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
| `nand_gate(...)=Err(INVALID_INPUT)` at the approved `validate_bit` `a` or `b` call context | Accept only when the descriptor binds that exact artifact, profile, export, static call-context identity, and message. |
| `Ok(None)` or `Ok(Err(e))` with an outer `panic_to_error` and nested payload | Encode `None` / `Err(e)` as payload constructors; never as a panic. |
| Model `Ok(256)` with host `u8` payload | Reject both `ret 0` truncation and trap matching. |
| Same message at a different site, or generic wildcard/prefix message rule | Reject absent an explicit, site-specific checked binding. |
| `running`, `stuck`, UB, unrelated/generated trap, or budget exhaustion | Never accept as a return, declared error, or termination witness. |
| Host `u16` / `int` value 256 narrowed to model `U8` | Refinement fails over the full target domain; no downcast or subset claim. |
| Measure dependency with `.total` only, `.mono` only, wrong theorem type, or a fuel default | Refuse the consumed model or fail the goal. |
| Same function text under different crate/artifact, export, or profile | Source evidence does not transfer; re-establish the whole source link. |
| Matching export and signature, but source branch behavior differs from bound WIR branch | WIR may refine the model; reject A3-source unless source execution or the total, terminal-observation-preserving simulation is proved. |
| Unsigned fixture, other signed base, ABI descriptor, or subject artifact | Cannot authenticate or compose as evidence for the selected signed subject. |

These NAND rows describe ABI matching only, not completed source evidence. VER32 E1–E8
remains authoritative for signed identity and proof composition.

## 9. Evidence and compatibility limits

Evidence binds the exact model, descriptor, WIR digest, entry and profile; source evidence
also binds the whole artifact and export map. Fixtures exercise this spec but do not
satisfy signatures. The contract preserves pure K0 and A0/A1 routes, upgrades no rung, and
leaves A3-WIR/source gates open as VER33 states. The verifier-derived ADL-020.2 report
encoding is specified in §§10–15; it adds no signed file or new proof scheme.

---

## 10. ADL-020.2 certificate identity and authority

The proof remains an ordinary VER32 claim PIF file. Its certificate id remains
`pif:sha256:<claim-file-digest>` under VER31 §13.2 and VER32 §8.3. A WIR refinement is not
a new proof scheme, and a WIR execution trace is not a substitute for a kernel proof. The
sign-off remains `pif-signoff 1` under VER32 §§3.7 and 3.9; its existing detached-signature
workflow remains the only signer authority. ADL-020.2 adds no signing key, owner waiver,
allow-list rule, or release rung.

The gate emits a deterministic `adl-refinement-report 1` projection for WIR refinement only,
after it has resolved, parsed and checked the exact PIF chain. This projection is report output, not a gate input,
not signed, not independently authoritative and not a new evidence scheme. The gate MUST
derive every field again from the actual PIF bytes, authenticated sign-off, resolved base
roles, kernel run and WIR/descriptor inputs. A producer-supplied projection is ignored as
evidence; a consumer MUST NOT infer a checked result from the presence of one.

The certificate's binding tuple is:

```text
(claim id,
 exact instantiated goal CTE and theorem type,
 signed ordered base (role, digest) sequence and base-environment digest,
 sign-off digest and the exact unambiguous principal authenticated against current
 allowed_signers and detached signature,
 exact model, ABI descriptor term, WIR program, FnId entry, mode and one fixed quantified
 profile,
 exact ordered proof-side and claim-file digests and full environment digest,
 kernel, reader and rules identities,
 verifier-derived transitive declaration and assumption footprint)
```

The goal theorem type is the binding CTE of the proposition the kernel actually checked.
The verifier checks it against the signed goal and against the regenerated expected
obligation for this exact model, descriptor, program, entry and mode. An id, source-level
claim name, metadata row or matching theorem name does not select or alter that type. The
sign-off's `goal` digest and the recomputed theorem-type digest MUST be equal. The complete
CTE is the theorem type inside the exact claim PIF bytes; the report carries its digest and
does not substitute a display CTE.

The base-role sequence is copied from the authenticated sign-off, in order, and compared
byte-for-byte as `(role, sha256)` entries with the gate's resolved E1 chain. The base
environment fold alone is insufficient because VER32 §8.3 deliberately excludes roles.
The sign-off digest and signature verification bind those roles. A base file cannot be
relabelled `model`, `wir`, `adl`, `library` or `proof` merely because its bytes or PIF
declarations happen to parse in that role.

Until VER32's open Q9 changes the role map, this report follows its current rule: the WIR
semantics file has role `adl`, and the program-by-value constant is in the single `model`
file. Generic ADL-WIR vocabulary remains in the signed ADL layer. The concrete ABI binding
`B` is a closed, checked PIF `def` in the signed `model` file, after the model types and
definitions it uses; its value has no free variables and refers only to earlier checked
names. It adds no `wir` or `program` role. This permits `B` to mention model-specific types
without making generic ADL vocabulary depend on a later model file.

The identity of concrete `B` is `(model role, signed model-file digest, declaration name
encoding, complete binding CTE of its value, binding CTE of its declared type)`. The v1
report carries the name, exact value CTE bytes, and type CTE digest; the signed file digest
and PIF check bind the complete declaration. `B` contains no digest of the model file that
contains it, so there is no self-reference; the gate derives the file digest after loading
and checking the signed base. The selected concrete declaration must be unique and follow
all declarations used by its type and value. A short name, display printer output,
producer-supplied hash, or reconstructed descriptor is never an identity.

The selected entry is VER25's `FnId`: a canonical natural index into the exact checked
`Program.functions` array. The verifier checks the index is in range and inspects that
function's actual ordered parameter types and result type against `B` and the regenerated
goal. An exported source name may map to this index only through the independently checked
export map; a PIF declaration name does not select the WIR entry. The complete program
value CTE binds `Program.functions`; `FnId` plus that program identity selects the actual
signature, so v1 adds no separate signature digest.

The `mode` is part of the regenerated goal, not an option chosen by the certificate
producer. `wir-refinement` means exactly the §5 WIR-level theorem for a bound `(P,e,m,B)`.
The v1 report format accepts only `wir-refinement`. Source equivalence remains the stronger
§6 theorem, but ADL-030 must first define and check whole-unit source identity; its report
bytes require a separately reviewed v2. A WIR theorem is never promoted to source
equivalence by changing a field.

PIF's `profile "…"` header remains a producer label (VER32 §8.1); it has no authority over
the single target profile or any `Src.*` identity. Each v1 report covers exactly one fixed profile:
`B`, its interpretation, and the regenerated goal must all be specialized to the single
`subject-profile` row. The verifier derives eligibility and refuses an unsupported profile.
A different producer label cannot repair a mismatch. Other profiles require their own
separately regenerated and checked goal/report; a row list never claims coverage of a set.

## 11. Canonical verifier-derived report encoding

The report projection has this versioned line grammar. It is emitted as UTF-8 whose bytes
are ASCII, uses one space between fields, uses LF after every line including the last, and
has no blank lines, comments, tabs, CR, trailing spaces or bytes after the final LF:

```text
adl-refinement-report 1
certificate pif:sha256:<64-lower-hex-claim-file>
mode <mode>
claim <claim-id>
goal sha256:<64-lower-hex>
goal-type sha256:<64-lower-hex>
signoff sha256:<64-lower-hex>
authenticated-principal-bytes-hex <lowercase-hex>
base-environment sha256:<64-lower-hex>
base-count <canonical-nat>
base <role> sha256:<64-lower-hex>
proof-count <canonical-nat>
proof <proof-role> sha256:<64-lower-hex>
environment sha256:<64-lower-hex>
rules sha256:<64-lower-hex>
check-profile <adl|plain>
kernel <crate> <semver> <40-lower-hex-commit>
reader <crate> <semver> <40-lower-hex-commit>
model <name-encoding-hex> sha256:<64-lower-hex-type-cte>
abi <name-encoding-hex> <binding-cte-hex> sha256:<64-lower-hex-type-cte>
entry-fnid <canonical-nat>
wir-program <name-encoding-hex> sha256:<64-lower-hex-value-cte>
subject-profile-count <canonical-nat>
subject-profile <profile-id>
support-count <canonical-nat>
support <claim-id> <support-kind> sha256:<64-lower-hex-goal-cte> sha256:<64-lower-hex-type-cte>
dependency-count <canonical-nat>
dependency <claim-id> <loaded-file-index> <role> sha256:<64-lower-hex-file> <kind> <name-encoding-hex> sha256:<64-lower-hex-type> <axiom-class-or-dash> <bucket-or-dash>
end
```

The shown field order is normative. In v1, `mode` is exactly `wir-refinement` and
`proof-role` is exactly `proof` or `claim`; there is no source-subject field. `role` is a
VER32 §3.9 role; `kind` is exactly one of the seven checked environment kinds `axiom`,
`definition`, `theorem`, `opaque`, `inductive`, `constructor`, or `recursor` (`prim` is a
role annotation on an existing name, `quot` is an operation, and neither is a kind).
`support-kind` is exactly `witness`, `total`, or `mono`; it names an independently
regenerated prerequisite goal, never an assertion supplied by the producer.
`name-encoding-hex` is lowercase hex of the
exact VER32 §3.6 `name` nonterminal bytes. `binding-cte-hex` is a complete binding CTE
encoding. The type digest is SHA-256 of the exact binding CTE of that declaration's type,
not display bytes. Digests have the algorithm prefix shown, exactly 64 lowercase
hex digits; commit ids have exactly 40 lowercase hex digits. A `canonical-nat` is `0` or a
nonzero decimal without a leading zero.

For `abi`, `binding-cte-hex` is the complete binding CTE of `B`'s value, and its digest
field is the type CTE digest for the same signed model declaration. `entry-fnid` is a
zero-based index into `Program.functions`; it is not a declaration name. The verifier
checks that function's actual ordered parameter types and result type directly against `B`
and the regenerated goal; v1 contains no separate signature field.

All other unquoted scalar tokens are single ASCII tokens with no whitespace or escaping.
`crate` is the exact Cargo package identifier recorded by the running checker, and
`semver` is its exact canonical SemVer version (including prerelease/build components when
present); the report writer never normalizes either value.
`claim-id` uses VER32 §4.2 rule R-GOL-3; `profile-id` uses VER32's `FIDENT` grammar and
is one fixed profile for this report. `loaded-file-index` is the zero-based index in the
complete `Loaded.files` order, including signed base, E7 proof-side files, and claim file.
For a kernel-derived constructor or recursor, it is the index of the owning inductive
declaration's containing file in `Loaded.files`.
`axiom-class` is the exact VER13 assumption id, or `kernel.logic.consistent` for a pinned
kernel-logic axiom; `bucket` is exactly `a`, `b`, or `c` as in VER31. Both are `-` for
non-axioms.
The `Loaded.files` sequence is ordered exactly as VER32 E1, E7 and E8 load the chain. The
dependency rows use that complete index for deterministic ordering; they are not sorted by
signed-base position alone. The seven kind tokens name checked environment entries:
`definition` includes ordinary definitions such as `casesOn`, `below`, and `brecOn`;
constructors and recursors are kernel-derived entries. A `quot` record is an operation,
not a kind; its resulting checked environment entries use their actual kinds. `Proj` is
an expression form, and `RecRule` is a computation-rule record embedded in a recursor, not
a named declaration.
Dependency traversal follows a `Proj` through its operand and owning structure, and follows
a `RecRule` through its constructor, `num_fields`, RHS, and legal inductive family owner.
`prim` metadata annotates an existing name and does not create a dependency kind. These
rules reuse the checked environment's exact kinds and do not invent report-only
declarations. A future change to
these mappings requires a separately reviewed report
version if it changes accepted report bytes. `authenticated-principal-bytes-hex` is the
lowercase hex of the exact sole nonempty principal output line returned by the current
VER31 §13.1 `ssh-keygen -Y find-principals`/verify workflow using the current trusted
`allowed_signers` file, excluding only its one line ending; it is not decoded or
normalized as Unicode. Multiple lines, no line, or malformed output refuses the report.

`base` rows reproduce every signed-base `(role,digest)` line in its original order.
`proof` rows reproduce the E7 files in chain order: zero or more `proof` rows followed by
exactly one `claim` row. Their combined length is bounded by VER32's 65-file chain limit;
the claim is last under E8. A repeated file digest, role-order violation, wrong
count, missing claim, extra claim, or mismatch with the resolved files refuses the report.
`certificate` repeats the existing VER31/VER32 `pif:sha256:` id for the exact claim-file
bytes, and therefore MUST equal the digest on the final `proof claim` row. The principal
bytes record the current signature-authentication result; by themselves they cannot
authenticate a sign-off.

There is exactly one of each scalar field shown, in the displayed order, and no unknown
field. Each counted sequence has exactly its stated number of rows and is non-duplicated
under its governing key. Subject-profile ids are nonempty and unique, sorted bytewise, and
come from `B` and the regenerated goal. The count MUST equal one; empty or multiple rows
refuse. This v1 report covers exactly that one profile, not the descriptor's profile set.
Other profiles require their own signed, regenerated, and checked goals and reports. The
profile is not copied from a PIF producer label. Support rows are sorted by
support kind, then claim id. Dependency rows are grouped with the root claim
first, followed by support rows in that order; within each claim they sort by
`Loaded.files` index, then decoded VER32 name-encoding bytes. No declaration can appear
twice within a claim's footprint.

For `wir-refinement`, `wir-program` names the program-by-value constant in the signed
`model` file and carries the SHA-256 of the exact binding CTE of its value. The checked
value is the WIR program; the signed base also binds the WIR semantics under the current
`adl` role. `entry-fnid` is the selected numeric index in that exact program. Source-equivalence is not
representable in v1; ADL-030 must define whole-artifact identity before a separately
reviewed v2 can add it.

Report v1 has its own gate-owned resource policy, distinct from PIF wire validity: any
encoder or decoder caps total report wire bytes (including hex expansion) at 64 MiB;
before hex conversion, each binding CTE field is capped at 1 MiB; and all `support` and
`dependency` rows together are capped at 1,000,000. The verifier checks CTE
sizes and decoder wire size before allocating expanded fields, stages the complete report
under these aggregate byte and row caps, then atomically publishes it only after all
checks succeed. Exhaustion refuses report
projection and emits no partial `verified` record; it does not change the PIF check result.
These caps are not hard aggregate heap, I/O, CPU, or time guarantees, and the resolver may
already hold individual input buffers. They are independent of the existing per-file PIF
limits and do not expand them.

This is a bounded projection, not a second parser for PIF. A decoder accepts version `1`
only. Unknown versions, fields, roles, modes, declaration kinds, duplicate scalar fields,
duplicate sequence keys, noncanonical whitespace, malformed hex, mismatched counts,
reordered fields, or report-policy exhaustion are a hard refusal; it never skips data for
forward compatibility. A future extension needs a separately reviewed format version.

The record repeats useful identities so a human or downstream verifier can inspect them,
but none is trusted because it appears here. The gate either regenerates the exact same
bytes from the checked inputs, or reports refusal with the first mismatching field. If any
report identity disagrees with the signed goal, sign-off, chain, PIF check, kernel run or
resolved WIR subject, the record is absent; a partially populated record is never
reported as verified.

## 12. What each binding proves

| Field | Verifier derivation | Refusal condition |
|---|---|---|
| `claim`, `goal`, `goal-type` | Match the claim id and binding CTE digest in the authenticated sign-off to the theorem's type in the checked claim PIF; regenerate the expected ADL obligation from the signed model and descriptor | Missing or duplicate goal, unsigned goal, different CTE, display-only comparison, or theorem that is not the required generated obligation |
| `signoff`, `base-environment`, `base` | Hash and authenticate the exact VER32 sign-off bytes; resolve its ordered base roles; recompute the E1 chain and E6 base fold | Unsigned/test-fixture sign-off, invalid signature, wrong role, changed base file, changed order, or base fold mismatch |
| `authenticated-principal-bytes-hex` | Run `ssh-keygen -Y find-principals` and `-Y verify -n coding-adventures-statement` against the current VER31-trusted allowed_signers file and detached signature; require exactly one nonempty output line | No match, multiple lines, malformed output, stale allow-list, or failed signature; a prior report's principal is never authority |
| `proof`, `environment` | Hash each exact E7 proof/claim byte sequence; check imports and fold the full environment after the base | Changed or missing proof bytes, claim not last, claim imports differ, or full fold mismatch |
| `rules`, `check-profile`, `kernel`, `reader` | Run all PIF checks and ADL goal-binding/refinement checks with the exact signed rules digest and sign-off `profile adl|plain`; record the runtime identities that actually checked the proof | Unavailable, withdrawn, mismatched or unrecorded identity; `plain` is not permission to skip ADL checks; a producer-supplied identity is never sufficient |
| `model`, `abi`, `entry-fnid`, `wir-program`, `subject-profile` | Resolve the exact signed terms; select the in-range `FnId` in `Program.functions`; inspect its actual ordered parameter types and result type; regenerate the typed `Matches`/`Refines` obligation for the one fixed profile | Same name with another type or role, another program-value CTE or signed file, out-of-range `FnId`, reordered/mismatched parameter or result types, producer-label substitution, or domain shrink |
| `support` | Independently regenerate each required witness/`.total`/`.mono` goal from the exact model, sign-off goal set and current measure policy; check each theorem's own type and dependency closure | Missing, extra, duplicate or wrong-kind support goal; helper name without its signed goal and checked theorem; inferred support from root theorem footprint |
| `dependency` | Recompute each root/support theorem's own transitive closure from its type and proof value, including self, over the full loaded chain; include owning inductive blocks and reached kernel-derived members | Missing, extra, duplicate or unresolvable dependency; omitted constructor/recursor or owning family; skipped projection/rule RHS dependency; broken family grouping; footprint digest without actual rows; unregistered or missing assumption |

The `dependency` rows retain each actual proof footprint, not just a summary hash. Derive
the closure separately for the root claim and for every support goal, from each checked
theorem's type and proof value, including the theorem itself, over the entire loaded
environment: signed base, every E7 file, and claim file. Do not compute it from only the
base or a source PIF declaration list. Each row identifies the exact declaration by
claim, role, file digest, checked kind, name, and type. For every axiom, `axiom-class` and
`bucket` are the gate's current registry/catalogue result; neither is inferred from a
prior report. Non-axioms carry `-` in both fields.

When closure reaches a kernel-derived constructor or recursor, it includes that checked
environment entry and its owning-file inductive block. `casesOn`, `below`, and `brecOn`
are ordinary definitions and appear as `definition`. `Proj` is an expression traversed by
the proof-footprint walk, not a report row; it traverses its operand and adds its owning
structure's inductive block and family. `RecRule{ctor,num_fields,rhs}` is a computation-rule
record embedded in a recursor, not a named declaration; the footprint walk adds the
constructor, traverses the RHS, and adds the owning inductive block. The verifier
validates the complete legal family group and its declaration order under VER32 §3.3;
family members are dependencies in their own right with kind `inductive`, `constructor`,
or `recursor`. It never creates `casesOn`/projection/rule-RHS pseudo-declarations, splits
a mutual group, or treats legal inductive recursion as a composition cycle.

The gate MUST compare every root and support closure with all emitted rows; it cannot
accept an empty or shorter producer list. The axiom footprint is the subset of each
closure whose checked kind is `axiom`, including every registered assumption reached
transitively. An axiom's own type is included. Required `.total`, `.mono`, and witness
goals are regenerated and checked independently under their own expected type and own
footprint; each must itself be among the authenticated sign-off goals and checked claim
theorems. Their presence in the root closure does not discharge them. If a goal consumes
a measure model, §7 remains controlling: the current A2-only restriction and no-other-
models call rule remain in force, and measured models are not eligible for this
refinement report. Missing, incompatible, wrong-type, or withdrawn `.total`/`.mono`
evidence refuses the report; it cannot be inferred from the root theorem's footprint.

The PIF claim file digest binds the exact proof bytes. `environment` is VER32's full
environment fold over the signed base, proof side and claim; `base-environment` is the
signed-base fold. `signoff` commits to the role vector, rules identity, goal list and
aggregate through the existing authenticated sign-off. The report's `proof` rows make
the proof-side/claim byte identities inspectable; they do not become part of the signed
base or require the owner to sign each proof regeneration.

## 13. Same-base proof replay and composition

A proof theorem may be reused only by replaying its exact PIF declaration and proof bytes
through the kernel under the target claim's exact signed base and current rules. The
replay MUST regenerate the target goal type and compare the complete binding CTE, not just
the theorem name, display text, claim id or previous report fields. The same-base check
compares both the complete ordered `(role,digest)` vector and `base_environment_sha256`;
the digest alone cannot distinguish role relabelling.

An `adl-refinement-report` is never a proof input, imported declaration, or authority for
another report. Reuse requires the underlying PIF proof-side declaration and proof bytes;
the verifier loads and checks them again. A report may identify a prior result for audit,
but that reference cannot discharge any target theorem or dependency.

When two checked claims use the same base, their proofs can be composed only if each
target goal appears in its own authenticated sign-off and each reused proof is checked
again as a theorem under that target's exact instantiation. A proof from one claim does
not inherit the other claim's `model`, ABI, WIR program, entry, fixed profile or mode. A
proof-side helper may be reused only as an E7 declaration reloaded and checked under the
same role sequence; the goal theorem and its goal record remain in the final claim file.

Composition is a directed dependency graph over exact theorem identities. Before replay,
an untrusted preflight may compute a conservative composition graph to refuse an apparent
cycle or establish replay order; that preflight cannot establish an accepted dependency
closure. After the kernel has checked the complete current chain, the verifier recomputes
the authoritative closure from that checked environment and emits only those rows. The
cycle check applies only to cross-goal reuse; it does not reject legal kernel inductive
recursion or a legal inductive family. PIF's dense, backward-only declaration rules
prevent file-local forward references; the explicit composition check prevents
cross-record or cross-certificate cycles from being hidden by prior reports. Every
transitive helper, model theorem, axiom, and WIR semantic declaration remains in that
goal's dependency rows with its checked axiom class and VER31 bucket.

A certificate from a different base is not a seal that can be substituted into the
current proof. Any changed base digest, role, ordering, ABI descriptor, model declaration,
WIR digest, entry/FnId, fixed profile, or expected theorem type requires a
fresh replay and a fresh certificate projection. If only the sign-off's goal set differs
while the base vector is identical, the target goal still needs its own valid signature
and aggregate entry; no previous `verified` flag transfers. No prior report or cross-run
accepted-result cache is authoritative. The verifier may memoize pure computations only
within this run, and it MUST recheck the current allowed_signers, signature, allow-list,
axiom registry/catalogue, rules version and withdrawal policy, and judging inputs for each
report. A prior `verified` value never bypasses a current check.

An absent transitive assumption is not made safe by declaring a smaller footprint.
Conversely, an extra assumption changes the checked dependency set and is reported; a
claim with an unregistered or forbidden axiom is refused under VER32 A2 and the actual
footprint remains visible. A missing `.total` or `.mono` in the transitive model closure
is refused under §7 even when a previously checked helper theorem mentions the function.

## 14. Test evidence and claim mode are separate

Exhaustive, property, fuzz and regression evidence continues to use the provenance and
coverage records of VER31. Those records identify the harness, input domain, corpus or
seed, exact subject and result. They are not rows in `proof`, they do not fill a PIF goal,
and they cannot replace a checked theorem. Conversely, this PIF certificate does not
claim that a particular fuzz campaign ran or passed. The gate derives the requested mode
from the signed claim and the exact subject; it does not accept a report field that says
`proof`, `fuzzed`, `source`, `equivalent`, or `verified` as authority.

An incomplete proof or missing evidence item is an explicit refusal for the requested
mode. The verifier does not silently downgrade a requested source-equivalence claim to a
WIR-refinement claim, a checked proof to a test result, or an A3 goal to an A2 model
theorem. Any lower status is computed and emitted under the existing VER31 rules, with
its actual category and open IDs; no new mode changes the rung table.

This WIR `Refines` report is not a source `Equiv` proof, not A3-source evidence, and not by
itself a per-operation or package claim proof or rung. The normal VER31 judge still
computes the category, claim evidence, and package rung from their own required signed
goals and evidence; the report cannot promote one.

## 15. Acceptance and refusal examples

| Input | Required result |
|---|---|
| Claim PIF proves the regenerated `Refines_B(P,e,m)` CTE; authenticated sign-off binds that exact goal and ordered base; the model constant's value CTE, `adl` semantics, descriptor, entry and rules match; dependency closure is complete | Emit `wir-refinement` report after actual kernel recheck; label it WIR-level only |
| Same theorem name but different instantiated entry, model type, ABI descriptor or mode | Refuse: the exact theorem type or bound declaration identity differs |
| PIF header producer label says `native`, while the signed descriptor and theorem quantify `rocq` | Use the signed descriptor's semantics; the label changes no identity or authority |
| `entry-fnid` is 2 and checked `Program.functions[2]` has ordered parameters `(U8, Bool)` and result `U8` matching the specialized `B` and goal | Accept only for this exact program, numeric index, ordered types, and fixed profile; a PIF declaration name does not select the function |
| One goal/report is presented as covering multiple profiles, or its single profile disagrees with `B` or the regenerated goal | Refuse the multi-profile claim or mismatch; issue separate signed, regenerated goals and reports for each profile |
| The v1 report has an empty `subject-profile` | Refuse: the v1 report requires exactly one supported fixed profile |
| Correct base fold but one `base model` file is labelled `library`, or role rows are reordered | Refuse: the authenticated sign-off role vector differs, even if the fold is equal |
| `pif:sha256` points to a replaced claim file, or `environment` covers a different E7 proof chain | Refuse after byte-hash or full-environment recomputation |
| A certificate record contains an unknown field, duplicate `mode`, unknown version, uppercase digest or extra trailing bytes | Refuse; do not ignore, normalize or partially parse it |
| Supplied footprint omits a transitive `Warrant.Assume.*` axiom or lists a declaration not reached by the checked theorem | Refuse the record mismatch; emit the verifier-derived actual footprint only |
| Reused helper proof has the same name but another signed base, role, type or dependency closure | Refuse substitution; reload and kernel-check under the exact target base |
| Two otherwise valid certificate records depend on each other through helper theorems | Refuse the cycle before composition |
| A v1 record requests `source-equivalence`, or a consumer treats a WIR report as a source report | Refuse the unknown v1 mode/version; never fall back or convert WIR evidence into source evidence |
| A reached constructor/recursor belongs to a legal mutual inductive block, but the dependency closure omits the owner/group or changes its family order | Refuse: the checked closure retains the owning block and valid family grouping; there is no separate derived-declaration table |
| PIF is valid but CTE conversion exceeds 1 MiB, the staged report exceeds 64 MiB, or row count exceeds 1,000,000 | Refuse report projection atomically; preserve the independent PIF validity result and emit no partial report |
| Principal lookup now returns two allowed principals, the signer was revoked, or the current allow-list differs from a cached result | Refuse after current authentication; prior principal/report/cache data is not authority |
| A `plain` sign-off profile is used to skip ADL goal checks, or `.total`/`.mono` is inferred from the root theorem closure | Refuse; all ADL checks and independent support-goal checks still apply |
| Exhaustive tests and fuzzing pass, but there is no exact PIF theorem proof | Report test evidence under its own provenance only; refuse the certificate request |
| A producer sets `verified=true`, changes rung fields, or omits a failing proof record | Ignore producer verdict fields; derive the result or refuse |

This protocol is limited to the pure scalar ABI/refinement slice described in §§2–7.
State, effects, floating-point, constant-time obligations, and CVE-specific templates
remain later work and cannot be represented as completed claims by this report version.

These rules define a report binding and replay protocol only. They do not establish
`source_equivalence`, close an A3 gate, alter VER31's evidence ladder, or assert any
certificate has been produced or accepted in the repository.
