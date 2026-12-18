# SAFEX09 — Source-Bound WIR Helper Receipts

**Status:** the scalar range helper is extracted and called by the checked
SafeX runtime; that runtime slice is implemented and tested. This document
still specifies the proposed, not-yet-implemented source-bound receipt adapter
for issue #21174. The future receipt would bind source bytes to a WIR-level
equivalence artifact. It would not prove Rust-to-WIR lowering or establish a
whole-language assurance claim.

## 1. Purpose and assurance boundary

SAFEX08 can independently recheck a DRAT proof only when its caller supplies
expected WIR and expected DIMACS reconstructed from independent inputs. This
slice defines how a small SafeX production helper may be selected from an
exact bounded Rust source snapshot, lowered through the existing confined Rust
frontend, associated with a separately specified WIR model, and paired with an
SAFEX08 artifact.

A successful receipt establishes all of the following concrete facts:

1. the receipt names the exact bytes of one `warrant-src-v1` source frame;
2. the selected source file, function, signature, and body spans are within
   those bytes and match the selector;
3. the confined frontend accepted the selected function and produced the
   committed WIR function encoding;
4. an independently supplied model identity and expected CNF match the
   artifact's WIR obligation exactly; and
5. the retained DRAT artifact passes the independent `drat-check` kernel.

It does **not** establish that the frontend's interpretation is equivalent to
Rust, that a source call is linked into the shipped binary, or that the model
is the intended SafeX requirement. The first two remain explicit trusted
assumptions/consumer evidence. Frontend acceptance is only a syntax/lowering
result. The receipt must say `source_to_wir_semantics: assumed` and
`linked_production_reachability: not_established` unless a later independent
source-semantics or build/linkage mechanism discharges them.

## 2. Versioned receipt inputs and identity

A receipt is reconstructed from four independently supplied inputs, never by
trusting fields copied from the artifact alone:

* **Source snapshot:** exact `warrant-src-v1` frame bytes, parsed by
  `parse_warrant_source_frame`. The frame digest is SHA-256 over the complete
  frame bytes. The selected file path is the canonical frame-relative path
  (for the current SafeX runtime crate root this is `lib.rs`, as used by the
  existing source-equivalence wrapper), and the file digest is SHA-256 over
  exact file content bytes.
* **Function selector:** exact path, function name, expected visibility,
  parameter names/types, return type, and expected source span. Parse the
  selected file with `rust_subset::parse_rust_file`; require exactly one
  matching function and compare the parser's byte-offset `FnDecl::span` and
  body span to the selector. Recompute the selected function's canonical
  identity from its exact source slice and structural AST encoding. Reject
  stale/missing spans, duplicate names, nested or generic forms outside the
  eligible profile, and any parse/lowering refusal.
* **Claim/model input:** a distinct stable claim ID, claim statement/version,
  independent model-builder ID/version, and digest of the model source or
  canonical model inputs. Reconstruct expected WIR model and expected DIMACS
  from these inputs and the freshly lowered selected function. Never accept
  expected DIMACS, model identity, or function identity solely from receipt or
  artifact fields. A changed claim/model digest creates a different receipt
  identity even if the formula bytes happen to coincide.
* **Proof artifact:** the SAFEX08 `EquivalenceProofArtifact`, checked through
  `verify_equivalence_artifact(expected_function, expected_dimacs,
  expected_miter_kind, artifact)` and the configured `EquivalenceArtifactLimits`.
  The expected function and formula must be independently reconstructed before
  calling this verifier.

Use domain-separated SHA-256 identities with a schema/version tag and
length-prefixed fields. The receipt identity commits to the source frame
 digest, selected file path and digest, function name/signature/body span and
source-slice digest, canonical lowered WIR encoding digest, lowering profile
ID, claim ID/version, model-builder ID/version and model-input digest, exact
expected DIMACS digest, miter kind, and SAFEX08 obligation identity. The
artifact's own WIR/CNF identity remains a nested commitment, not a substitute
for reconstructing any input. Include the kernel name/version and successful
kernel result in the returned report; do not make the kernel result caller
editable evidence.

The source snapshot parser already provides finite admission bounds: at most
128 MiB frame, 4096 files, 8 MiB/file, 64 MiB aggregate content, normalized
UTF-8 `.rs` paths, and bounded tree depth/entries. The receipt parser must
reject before copying source contents and must use the SAFEX08 artifact
admission limits before formatting/hashing/parsing artifact strings. Any new
receipt-specific serialized input must have an explicit byte/record quota and
one-over tests. Do not claim producer peak-memory bounds from post-serialization
artifact size checks; either bound serialization before growth or report that
producer serialization peak is outside this receipt's bound. The SAFEX08
byte caps currently apply after the solver has produced DIMACS/DRAT strings
and before producer-side kernel replay; they do not bound solver memory or
peak serialization allocation. `SymbolicConfig` also has no general bit-width
cap today. This receipt must not imply a whole-solver or total-process memory
bound; a separate bounded serializer/solver-budget slice is required for that
claim.

## 3. Eligible source profile and fail-closed rules

The first profile is a single-file, single-function proof target. It supports
only source and WIR constructs explicitly enumerated by the adopter's receipt
profile. It refuses on unsupported types, operations, casts, effects, external
calls, function pointers, macros, loops, memory access, panic paths, unresolved
names, or control-flow/termination not accepted by the selected proof query.
It refuses if any operation's Rust semantics differ from the WIR lowering or
symbolic evaluator semantics unless that difference is proven irrelevant by a
separate exact rule in the profile.

The current WIR lowering maps Rust `&&`/`||` to eager boolean `BitAnd`/`BitOr`.
That is not short-circuit Rust semantics in general; the initial helper profile
therefore requires a pure, total right-hand expression without effects, traps,
or unsupported operations, or refuses the helper. Arithmetic is lowered with
`OverflowMode::Wrap`; proof profiles must state and match the Rust source
integer type/overflow behavior, and may not silently equate checked arithmetic
with wrapping arithmetic. The current AST/lowering path does not model
`checked_add`/`Option`/`?` as an exact checked-counter helper; `WorkMeter::charge`
is therefore not an eligible first target without a separate faithful model.

The receipt must distinguish parser success, lowering success, symbolic proof
success, independent certificate-kernel success, source semantic faithfulness,
and linked production use as separate fields. Unsupported or ambiguous source
is `Refused`/`Unknown`, never a weaker proved result.

## 4. Source selection and call-site evidence

The existing `source_equivalence` module is designed for refusal-only export
selection and does not provide a source-bound helper receipt. A receipt API
must add an explicit helper selector rather than reinterpret public-export
selection. It records the helper's AST span and the exact source slice so edits
before, inside, or after the helper are visible through the file/frame digest
and selector checks.

For an adopter claiming “production-called”, the receipt inputs must also
include a source-visible direct call edge: caller file/function identity,
caller function span/body digest, call expression span, and the callee path.
The source analyzer may report that this edge appears in the snapshot, but
without an independently validated call graph/build linkage it must report
`linked_production_reachability: not_established`. A source call edge alone
must not be promoted to proof that the compiled artifact invokes the helper.
The adopter's build/runtime tests or separate linkage evidence must substantiate
that fact.

## 5. Minimal SafeX adopter candidate and dependency

The smallest plausible production helper is a scalar range classifier:

```rust
pub(super) fn scalar_range_relation(value: u32, start: u32, end: u32) -> u8 {
    if value < start { return 0u8; }
    if value > end { return 2u8; }
    return 1u8;
}
```

The result codes are fixed: `0` means below the range, `1` means inside the
closed range, and `2` means above the range. Evaluation order is part of the
claim: test `value < start` first; only if false test `value > end`; otherwise
return inside. For reversed endpoints where both tests hold, below-start wins
and the helper returns `0`. At `value == end`, the range includes the endpoint
unless the first below-start test applies. The claim quantifies over every
`u32` triple, including reversed endpoints and values that are not Unicode
scalars. The production caller supplies a scalar converted from `char`; the
proof does not narrow the helper's input domain to those call-site values.

The helper belongs in a standalone parseable source file such as
`src/scalar.rs`, declared by a private crate-root `mod scalar;`. The restricted
`pub(super)` visibility is supported by the confined Rust parser and permits
the sibling `program` module to call it without adding a public crate API. The
source-bound selector hashes and parses the exact helper file and binds the
selected function's `pub(super)` signature and body spans. Other restricted
visibilities, including `pub(crate)`, are outside the parser profile and must
be refused.

The helper is extracted in `src/scalar.rs`, declared by private `mod scalar;`,
and called by `class_matches_checked` immediately after the existing
`meter.charge()`. The caller maps `0` to the existing `high = mid` path, `2` to
`low = mid + 1`, and `1` to the existing `Ok(!class.negated)` result. Runtime
tests show checked matching uses the helper and preserves results, including
direct classifier cases for reversed endpoints. The helper keeps the
below-first comparison order, adds no duplicate endpoint comparisons in the
caller, and leaves the charge count and binary-search transitions unchanged.

This production-source change does not implement the source-bound receipt
adopter described by this spec. That adapter remains future work; the current
slice adds no source-to-WIR semantic proof or linked-production receipt.

The current confined parser/lowerer accepts this standalone source profile:
`pub(super)`, three `u32` arguments, `u8` return, suffixed `u8` literals,
comparisons, `if`, and explicit `return`. A symbolic WIR model independently
encodes the priority relation into an eight-bit result from unsigned `u32`
comparisons. The complete 96-bit input domain is covered symbolically, not by
finite testing. The query must use explicit `SymbolicConfig` limits and the
SAFEX08 certificate admission defaults, and must retain exact DIMACS/DRAT and
independently reconstructed expected CNF. `Proved` is acceptable only for a
bit-blasted mismatch obligation with a fresh retained-certificate kernel check;
a structurally false miter may be recorded as a smoke test but is not the
nontrivial classifier receipt. Wrong priority and wrong endpoint models must
produce counterexamples. A local feasibility probe accepted and lowered the
helper, produced a bit-blasted DRAT artifact, and independently reconstructed
matching CNF; its artifact and limits are recorded outside the source repository
in `/workspace/safex-warehouse/probes/source-range/README.md`. That probe is
conditional WIR-scope feasibility only. It is not a source-bound receipt, does
not prove Rust source semantics, and does not establish linked production use.

The extracted classifier preserves the checked matcher's existing charged
range classification and binary-search behavior. The source-bound receipt,
source-semantics proof, and production-linkage evidence remain future work.
`WorkMeter::charge` remains a poor first target because it depends on checked
overflow, `Result` construction, and early error control that the current WIR
profile does not faithfully represent.

## 6. Trust inventory and assurance tier

A valid source-bound receipt provides **WIR helper equivalence with retained
kernel-checked certificate**, conditional on:

* the confined Rust parser/lowerer and their AST span accounting;
* the WIR semantics, symbolic execution, miter construction, and model builder;
* the assumption that the selected source helper's Rust semantics match its
  WIR lowering profile;
* the assumption that the independently supplied claim/model is the intended
  requirement; and
* separate evidence that production build/linkage reaches the source call
  edge.

The DRAT checker is independently exercised and is the only component that
checks the retained certificate. The receipt does not claim a source-level
formal proof, a proof of the frontend, whole-language conformance, all inputs
for source semantics, or an unconditional SafeX release-tier promotion.
Assurance reporting must keep the source semantic and linkage gaps visible and
must not rename this result “Verified SafeX” without separate review and
closure evidence.

## 7. Required tests when implemented

The infrastructure slice must test:

* exact-source binding: change a byte in the selected function, signature,
  function span, selected path, or caller edge and reject the old receipt;
* file/frame changes outside the function and reordered/duplicate/missing
  selectors reject stale or ambiguous identities;
* wrong function, wrong claim ID/version, wrong model-builder identity, wrong
  model input digest, wrong expected CNF, wrong miter kind, altered proof, and
  absent proof reject;
* independent expected function/CNF reconstruction is required; replaying
  only the artifact's own fields cannot pass as source-bound verification;
* source frame, selector, function encoding, DIMACS, DRAT, and serialized
  receipt quotas reject one-over values before large allocations/parsing;
* unsupported constructs/effects, eager-boolean side-effect cases, checked
  arithmetic, and unsupported return/control-flow paths fail closed;
* successful scalar range-classifier receipt checks the exact helper and
  below-first priority model, retains its artifact, and passes a fresh
  independent kernel check;
* reversed interval input where both below and above predicates are true returns
  code 0; an above-first mutant is falsified; equality at the upper endpoint
  returns code 1, and an exclusive-end mutant is falsified;
* an inequivalent or mutated helper cannot receive a proved receipt.

A finite table of inputs may be included as regression coverage but is not
substitute for the symbolic WIR equivalence proof and is never reported as
exhaustive over `u32`.
