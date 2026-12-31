# VOS32 — Warrant-Derived Implementation Stubs and the Confinement Checker

**Status:** Draft. Nothing here is implemented: no generator, no checker,
no derived test kit. The uart pair (`vos-uart-contract` / `vos-uart-poll`)
is the worked shape this document standardizes — hand-written today what
the generators will emit tomorrow. VOS-040d ([VOS04](VOS04-component-catalogue.md)
section 5.3) is the reason this document exists: lowering arbitrary Rust
refused at parse, so the proof lane stops ingesting implementations and
starts generating the only shape it can already lower.

**Layer:** Program model, beside [VOS02](VOS02-interface-contracts-and-profile-linking.md).
VOS02 answers how several implementations realise one contract; this
document answers what an implementation is allowed to *be* — the generated
stub, the human fill, and the checker that keeps the fill inside the
lowerable fragment. No subset language is defined anywhere in this
document: full Rust syntax stays legal input, and confinement is enforced
at the fill boundary, fail-closed.

**Parent:** [VOS00](VOS00-verified-os-program.md) (the verified OS program).

**Builds on:** [VOS01](VOS01-component-contract-model.md) (component shape),
[VOS02](VOS02-interface-contracts-and-profile-linking.md) (document layout,
the interim-to-natural tuple rule 4.4),
[VER04h](VER04h-warrant-derived-evidence.md) (generated evidence),
[VER04j](VER04j-warrant-v1-extensions.md) (bindings, faults),
[VOS31](VOS31-host-model-sat.md) (the SAT lane that ingests the fragment),
[RS01](RS01-rust-grammars.md) (full-syntax parsing for tooling; explicitly
NOT for lowering — section 7 explains why the proof lane never uses it).

## 1. The problem (what VOS-040d proved)

Lowering arbitrary Rust to the proof lane is blocked at every stage:
attributes and `const fn` refuse at parse, `wrapping_shl` refuses at
lowering, and behind those stand traits, const-eval, drop glue and overflow
semantics — reimplementing `rustc`'s middle end. Extending the hand-written
subset parser concedes the game one construct at a time with no convergence
proof. VOS32 inverts the direction: the proof lane never learns more Rust.
Instead the generator emits the only shape the lane already lowers, and the
checker rejects every human fill that escapes it.

## 2. The three generators (SG rules)

From one Warrant contract (iface, records, enums, ops, models, bounds),
`vos-link` derives three artifacts. Generation is deterministic: same
contract bytes, same stub bytes.

- **SG1 (contracts crate).** The Rust trait, the error/reply enums with
  their variants and payloads, and the bound ceilings from `contract.vos`.
  Hand-written today (`vos-uart-contract/src/lib.rs` shows the exact shape);
  generated tomorrow. The trait is the *only* public surface the stub may
  implement.
- **SG2 (test kit).** `evidence.bindings`, the sabotage plan skeleton, and
  the generated harness are derived from the ops and their types — not
  handwritten per crate. Faults attach by type shape (`drop-state-update`
  on natural-tuple ops whose successor repeats the state type, `field-flip`
  on record projections), so a new contract arrives with its fault plan.
  Today's hand-written bindings are the conformance target: derived output
  must be identical on the uart contract.
- **SG3 (stub implementation).** The impl crate skeleton: `State` struct
  from the `Impl` record (field for field, same order), one `fn` per op
  with the exact signature (natural tuples stay tuples), the ghost face
  fully generated (Image/AbsW mirrors plus mechanical forward-convert,
  call, convert-back — no human fill inside ghost), and `bound` rows copied
  from the contract ceilings as obligations. Op bodies are `todo!()` in
  marked fill regions; everything else is read-only generated code.

## 3. The lowerable fragment (what fills may contain)

A fill is a sequence of statements over the state fields and op
arguments using exactly: `let` bindings, struct construction and field
projection, tuple construction and `.0`/`.1`, `if`/`else` (no `else if`
chains — nest instead), `match` on enums with all variants covered,
bounded `for` over `0..N` with a literal `N`, `return`, and integer/boolean
operators. Types are exactly `bool`, `u8`/`u16`/`u32`/`u64`, the contract's
records and enums, and tuples thereof.

## 4. Confinement (CF rules — the checker)

- **CF1 (reject list).** The checker parses each fill with the full-syntax
  RS01 grammar and rejects: `unsafe`, `extern`, `while`/`loop`, recursion
  (direct or mutual), closures, trait objects (`dyn`), generics on filled
  functions, macros except `todo!`/`unreachable!` (which themselves fail
  the build), any `use` outside the contract crate and `core` scalar ops,
  float types, and any integer op outside the checked set (`+ - *` must be
  `checked_*`/explicit-`wrapping_*` with the wrap justified in a comment
  naming the abstract model line that allows it).
- **CF2 (ghost is generated).** Human edits inside the ghost module are a
  hard error. Ghost must forward each production op through exactly one
  call — the checker compares call counts, not text.
- **CF3 (bounds travel).** The stub's `bound` rows are obligations on the
  fill. Until the step-counter lane (VOS-D089) lands, bounds are checked by
  review; the checker enforces only presence and ceiling conformance
  (today's CC09). A fill that splits one op into helpers keeps the bound
  on the entry op and the helpers inherit it.
- **CF4 (no silent escape).** Anything the checker does not explicitly
  admit is rejected. The reject list is documentation; the admit list in
  section 3 is the rule.

## 5. Certificates and reliance

The stub carries the contract digest; the first fill binds exact sources
by sha256 (today's `impl-sat.toml` tripwire, generalized). Any source drift
invalidates every row until re-proved. A composite that calls an already
certified op lowers the call through the callee's *reference* (its Warrant
model), never its body, and records the reliance edge with the callee's
digest. The composition checker (gated on this document, not part of it)
re-verifies the chain in milliseconds; re-solving is never required.

## 6. Timing and bounds

Contracts already carry ceilings (`ceiling <op> steps/heap/depth` in
`contract.vos`); the stub copies them as `bound` rows on every op including
ghost-only `alpha_w` (compared, not enforced, per CC09's note). Timing
expectations beyond steps/heap — interrupt latency, worst-case drain time —
are named in the contract as datoms on the op (a `latency` model beside
`build`/`dec`) and travel into the stub as documented constants, not as
checked claims: no lane measures wall-clock today, and a constant that
pretends otherwise would be a lie. When a measurement lane lands, the
datoms become its inputs without changing the stub shape.

## 7. Acceptance and non-goals

This document is accepted when: (a) SG1/SG3 regenerate the uart pair
byte-identical to the hand-written crates (modulo fill bodies); (b) the
checker accepts `vos-uart-poll/src/lib.rs` unchanged and rejects a crafted
escape suite (one file per CF1 item — `unsafe`, `while`, recursion,
closure, float, bare `+` — each refused with the rule named); (c) SG2
derives bindings identical to the hand-written uart bindings including the
fault lines.

Non-goals: changing Warrant syntax (no new keywords — bounds, models and
datoms already suffice), replacing the RS01 full grammars (tooling keeps
them; the proof lane never parses with them), and the step-counter or
composition checkers themselves (separate documents, gated on this one).
