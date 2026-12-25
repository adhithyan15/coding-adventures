# SAFEX08 — Retained WIR Equivalence Proof Artifacts

**Status:** implementation slice for issue #21173. This specification adds a
WIR-level proof artifact API to `warrant-ir`; it does not establish Rust source
semantics or validate the Rust-to-WIR lowering.

## 1. Purpose and boundary

`Prover::prove_equivalence` currently returns a verdict after constructing an
equivalence miter and asking `cdcl-sat` to solve it. Although the solver can
emit a DRAT refutation and the code checks it, the public result discards the
DIMACS and DRAT text. A caller therefore cannot retain or independently replay
the proof.

The additive API returns the exact DIMACS formula and DRAT proof for an UNSAT
equivalence miter. A separate verifier compares the artifact to expected WIR
and DIMACS inputs and checks the proof with `drat-check`, without invoking the
solver and without trusting the prover's verdict. Existing verdict APIs remain
available and keep their current behavior.

This proves only that the artifact's DIMACS formula is UNSAT under the trusted
DRAT kernel. The obligation commitment identifies the selected WIR function
and exact DIMACS bytes. It does not certify that Rust source was translated
faithfully into that WIR, that the specification circuit is the intended SafeX
semantics, or that any production source calls the selected function. Those
are separate source-binding and frontend obligations.

## 2. Artifact format

`EquivalenceProofArtifact` contains:

* schema version `wir-equivalence-proof-v1`;
* a 32-byte SHA-256 obligation identity;
* the exact original DIMACS text supplied to the kernel;
* the exact DRAT text emitted by the solver and accepted by the kernel;
* a miter kind distinguishing a structurally false mismatch circuit from a
  SAT-encoded mismatch circuit.

The obligation identity is
`SHA256("WIR-EQUIV-PROOF-V1\0" || LE64(len(function)) || function || LE64(len(dimacs)) || dimacs)`.
`function` is the exact pretty `Debug` encoding (`{function:#?}`) used by this
schema, including the function's name, parameter types and labels, return type,
ordered blocks, instructions, and terminators. The exact CNF DIMACS bytes
commit to the miter, including the specification circuit produced by the
caller's `spec_builder`. A change to the encoding requires a schema revision.

The artifact is WIR-scope evidence. Its identity is not a signature and does
not establish source provenance. Verification takes the expected WIR function
and expected DIMACS bytes reconstructed independently by the consumer. It
requires exact equality with the function encoding and DIMACS bytes carried by
the artifact before checking DRAT. Merely passing the artifact's own identity
or its own CNF back as the expectation is not an independent obligation check.

## 3. Additive API and fail-closed behavior

Add `Prover::prove_equivalence_with_artifact`, taking the same WIR function,
symbolic arguments, memory, and specification builder as
`prove_equivalence`. It returns one of:

* `Proved(artifact)` only when the miter is UNSAT, the solver
  emitted DIMACS and DRAT, and the independent `drat-check` kernel accepted
  those exact bytes;
* `Falsified { counterexample }` when the miter is SAT;
* `Unknown(reason)` for unsupported symbolic execution, a bounded or incomplete
  path, solver budget exhaustion, absent proof output, empty obligations, or
  any kernel rejection.

The new verifier accepts an expected WIR function, independently reconstructed
expected DIMACS bytes, the expected miter kind, configured artifact byte
limits, and an artifact. It rejects an
unsupported schema, a function/formula/miter-kind mismatch, an inconsistent
recomputed identity, malformed DIMACS, and any DRAT proof refused by
`drat-check`. It does not call
`cdcl-sat`. Consumers must reconstruct the expected formula from their
expected WIR/model inputs; the verifier does not infer that a caller's
expectation is semantically correct.

Every source string is length-checked before expected-function formatting,
comparison, hashing, or kernel parsing. Defaults cap function encoding at
1 MiB, DIMACS at 8 MiB, DRAT at 16 MiB, formula clauses at 50,000, formula
literals at 250,000, proof steps at 50,000, and proof literals at 250,000.
These defaults cover the SafeX scalar helper obligations; broader WIR adopters
can opt into larger explicit limits. The producer applies byte caps before its
own kernel replay. An allocation-free preflight counts records and literals
using the kernel's line and token boundaries, limits a DIMACS header to its
four grammar tokens, and checks declared DIMACS variables/clauses before
parsing. After admission, `drat-check` keeps its existing variable-index and
proof-work limits. These independent bounds limit both parser vectors and the
kernel's later clause/step processing.

A structurally false miter may still carry a valid artifact: the producer
encodes the false formula as an explicit contradictory CNF, and the kernel
checks its DRAT proof. The miter-kind field records that structural case; it is
not misreported as a nontrivial SAT-derived result.

The existing `prove_equivalence` API remains source-compatible and retains its
current `VerificationVerdict` behavior. The new API's stronger result is
available only to callers that retain and independently check its artifact.
This artifact API certifies complete-return paths only. Before invoking the
caller's `spec_builder` or growing its specification circuit, the artifact
producer performs a conservative, bounded CFG preflight over the selected WIR
function. Global structural admission happens first: the function must be
nonempty and within the fixed 4,096-block cap, block IDs must be unique, and
every `Jump` and `Branch` target in every declared block must name an existing
block. This includes disconnected blocks; a dead block with a missing target
is malformed and is refused with `Unknown` before `spec_builder` runs.

After global structural admission, the preflight starts at the first block in
`Function::blocks`, visits `Jump` targets and both `Branch` targets, and
ignores disconnected blocks when checking reachable behavior. It refuses with
`Unknown` if any reachable block ends in `Unreachable` or `Return(None)`. Both
branch edges are treated as reachable regardless of constant conditions, so a
syntactically reachable but semantically infeasible bad terminal may be
conservatively refused. A disconnected, structurally well-formed dead block,
including a disconnected `Unreachable` block, does not prevent a proof.

The preflight constructs a bounded ID index, visited bitmap, and work queue;
it checks at most two outgoing edges per declared block for structural
validity and at most two outgoing edges per reachable block for behavior. ID
lookup uses an ordered map. This bounds its temporary state and work before
model-building. A malformed function or failed preflight returns `Unknown`
without calling `spec_builder`. Existing symbolic execution still rejects
cut-off paths, step/path budget exhaustion, and other incomplete execution
after the specification is built. The preflight is exclusive to the
retained-artifact producer; legacy `execute_function` and legacy verdict APIs
keep their existing behavior. This does not make the verifier infer
completeness from the artifact: callers still reconstruct expected function,
model, and CNF independently.

## 4. Required negative controls

Tests must include one-over cases for each configurable byte limit using small
inputs, plus bounded-function formatting rejection. Tests must include a
nontrivial equivalent WIR function/specification pair
whose returned artifact passes a fresh kernel check; a structurally trivial
case whose artifact is correctly marked and checked; an inequivalent pair that
returns a counterexample and no proof artifact; altered DIMACS; altered DRAT;
an artifact presented with a different expected function/formula; malformed
proof bytes; and an exhausted solver budget. The checks must show that no
failed or unknown run yields a certified artifact.

## 5. Rust source and assurance limits

This slice does not establish source identity, source-to-WIR simulation,
SafeX language conformance, resource accounting, or a release-tier promotion.
The WIR frontend and symbolic executor remain trusted assumptions for any
claim relating WIR behavior to Rust. A future source-bound receipt must bind
the exact source snapshot, selected function, lowering, claim, and this
artifact without treating frontend acceptance as semantic validation.
