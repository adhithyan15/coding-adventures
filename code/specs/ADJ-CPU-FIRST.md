# ADJ-CPU-FIRST — Nondeterminism at the Edges, Recorded; Determinism in the Core, Recomputed

> **Status (2026-12-15): design proposal.** Nothing in this document is
> implemented as a whole. Section 12 maps each requirement to what exists in
> the repo today and what is missing. Section 14 splits the work into
> separately shippable phases. Experiments ADJ102 (done), ADJ103 (in
> progress) and ADJ104 (planned) are the evidence ladder; their result
> documents are not part of this spec and are cited by number only.
>
> **Revision 4** folds in a third and fourth review (precise digest scope,
> independent recomputation and its completeness limits, an unpredictable
> sample seed, execution attestation, two implementations, and smaller
> items); Q15 to Q17 record the owner decisions they raise.
>
> **Revision 3.** Two security reviews are folded in. The trust-anchoring
> protocol (authenticated log, registry, signatures, erasure) lives in its own
> section 8A so the core architecture stays readable; its requirements are
> normative. Revision 2 folded in a first review (rollback and truncation,
> unauthenticated signatures, approval binding, canonicalization, cache
> forgery, injection, self-asserted tiers, replay isolation, circular call
> counting, personal data). Items needing an owner decision are marked
> **BLOCKED** with a stated safe default (section 17).
>
> Builds on, and does not duplicate:
> [ADJ-OVERVIEW](ADJ-OVERVIEW.md) (pipeline map and invariants),
> [ADJ-LADDER](ADJ-LADDER.md) (two-arm proof that reasoning lives in the
> framework), [ADJ-VER-adoption-roadmap](ADJ-VER-adoption-roadmap.md) (the
> VER bar for ADJ packages), [ADJ08](ADJ08-audit-replay-tooling.md) (replay),
> [ADJ57](ADJ57-byte-provenance-pipeline.md) (byte provenance and the CAS),
> [ADJ09](ADJ09-rule-compilation-pipeline.md) (rule compilation and source
> conflicts), [ADJ-A9](ADJ-A9-multi-source-corroboration.md) (multi-source
> corroboration), [ADJ73](ADJ73-defeasible-rule-precedence.md) (precedence),
> [VER00](VER00-verified-shipping-program.md) section 8 and
> [13-capability-security](13-capability-security.md) (capabilities).

## 1. Motivation

The owner's framing, in the owner's own words:

> "LLMs are exceptionally good at taking messy often contradictory input from
> humans and then condensing them into something we can reason over... that
> is the part that probably requires GPUs. Once the input has been extracted,
> can we move the 'inference' or the smarts part of it to CPUs so that we can
> make that faster, cheaper, easily auditable, defensible and then replayable
> and make it easy to correct."

> "You can always fall back on a large LLM for things that are more complex."

> "The idea is not to produce the right answer. Sometimes there is no right
> answer. The idea is to produce highly defensible and auditable work that has
> a very local cost to correct."

> "Abstention is far better than hallucination in certain highly regulated
> environments."

Four goals follow, and every requirement below traces to one of them.

- **G1, CPU-first.** As a performance matter, shift as much of each decision
  as possible onto CPUs, which are cheaper and more abundant than GPUs. A
  model is used for what only a model can do (reading messy human input) and
  for nothing else.
- **G2, defensible and auditable.** Every output carries a proof tree whose
  leaves are cited, byte-addressed facts, each attributed to a producer
  (a document, a model, a human) at an explicit trust tier.
- **G3, replayable and deterministic.** Replaying a decision reproduces it
  bit-for-bit, on a machine with no model and no network authority. The one
  exception is a decision whose payload was lawfully erased (8A.5), which is
  reported as such and never silently re-derived.
- **G4, locally correctable.** A correction is a log entry. Before it is
  applied, the system shows exactly which outputs it will change. After it is
  applied, the system shows every other output is byte-identical, at a cost
  that is linear in the number of decisions for hash comparison and touches
  only the affected decisions for re-derivation (section 11.1).

This is not a new direction for the ADJ stack. ADJ-OVERVIEW already states the
design principle "shrink the model down, push intelligence into the
framework," and already lists the two asymmetries (expensive model, cheap
checkers). ADJ-LADDER already measures that reasoning lives in the framework.
This spec generalizes the same principle from "which component reasons" to
"which component is allowed to be nondeterministic, and how that
nondeterminism is fenced."

### 1.1 The core principle

> **Nondeterminism at the edges, recorded; determinism in the core,
> recomputed.**

Every nondeterministic producer (a large LLM, a small model, a human reviewer,
a network fetch) is called **once**. Its output becomes a recorded,
content-addressed, cited input. Everything downstream is a deterministic CPU
function of recorded inputs. Replay reads the record; it never re-calls the
producer.

The practical consequence for a regulated reader: the question "would the
system say the same thing tomorrow?" has a mechanical answer, because
tomorrow's run is a recomputation from a frozen log, not a fresh sampling.

## 2. Non-goals

- **Not claiming correctness.** The system produces defensible, auditable
  work. A fully cited, bit-exactly replayable decision can still rest on a
  wrong extraction or a wrong rule. The claim is that the wrongness is
  findable and cheap to fix, not that it is absent.
- **Not replacing large LLMs for the long tail.** The cascade (section 6)
  escalates to a large LLM on purpose. The target is a falling escalation
  rate, not zero.
- **Not claiming per-training-example attribution.** When a small model
  extracts a fact, the record names the model and the training-run manifest.
  It does not claim to say which training examples caused the output; only
  approximate methods exist, and none is part of this spec.
- **Not a new rule language or IR.** Facts and rules are the existing ADJ
  surfaces (adj-lang, logic-engine). This spec adds a record around them.
- **Not a sandbox.** Capability interfaces reduce authority; they are one
  layer among several (13-capability-security, VER00 section 8.6.4: "interfaces
  alone are not a sandbox").

## 3. Vocabulary

- **Producer.** Anything that emits an input the core did not derive: a large
  LLM, a small extractor, a human reviewer, a document fetch.
- **Edge.** The boundary where a producer is invoked. Edge code is the only
  code allowed to hold network, model-API, clock or randomness authority.
- **Core.** Everything that consumes recorded inputs: pointer verification,
  precedence resolution, the rule engine, proof checking, index computation.
  The core holds no host authority beyond reading the log.
- **Record.** One append-only, content-addressed entry in the decision log
  (section 8).
- **Claim.** An extracted assertion: a predicate from the fixed vocabulary
  applied to arguments, with byte-range pointers to its evidence.
- **Pointer.** A byte-range reference into a content-addressed input:
  `(input_hash, start, end)`.
- **Admissible span.** A byte range of an input in which a given predicate
  slot is permitted to take its value (section 5.4).
- **Typed abstention.** The engine's answer when no proof exists, carrying a
  reason code, as opposed to a guessed answer.
- **Blast radius.** The set of outputs whose proof trees depend on a changed
  premise.

## 4. Architecture overview

```text
 EDGE (nondeterministic, called once, recorded)        CORE (deterministic CPU, recomputed)
 -------------------------------------------           ---------------------------------------
  documents / human messages ----+
                                 v
   T0 deterministic lookup ----+
   T1 small CPU extractor -----+--> Extraction Record --> pointer + admissibility verifier
   T2 large LLM (escalation) --+    (claims, pointers,        |
   T3 human reviewer ----------+     producer identity)        v
                                                          precedence resolver (trust, recency,
                                                          authority) over BOTH sides of a conflict
                                                                |
                                                                v
                                                          ADJ rule engine (logic-engine)
                                                                |
                                                                v
                                                  Decision Record: output | typed abstention,
                                                  proof tree, rulebook + engine versions
                                                                |
                                                                v
                                                  Dependency index: premise -> outputs
```

Escalated T2/T3 outputs also flow to a **distillation queue** that trains the
next T1 (section 6.4). That feedback is the only place a model's output
influences a future model, and it is itself a recorded, versioned event.

## 5. The extraction contract: "extract, don't resolve"

### 5.1 Both sides of a contradiction are claims

When sources disagree, the extractor emits **both** claims, each with its own
citation. It never picks a winner. The precedence rules resolve the conflict
on the CPU, using only recorded attributes (trust tier, recency, authority).

This is already the philosophy of ADJ09 "Conflicts Between Sources" (both
rules fire, both proofs are in the DAG, the answer is `disputed`) and of the
engine's source-disagreement machinery described in ADJ-A9. The new
requirement is that **extraction from human input follows the same discipline
as rulebook compilation**: contradictory human statements become contradictory
facts, not a model's reconciliation of them.

- **Requirement 5.1-R1.** An extractor MUST NOT drop, merge or rank
  contradictory source statements. *Check:* a conflict fixture (two input
  documents asserting incompatible values for one slot) must yield two
  claims; a test that merges them fails. ADJ104 supplies the measurement.
- **Requirement 5.1-R2.** Resolution of a conflict MUST be performed by a
  deterministic function of recorded claim attributes, and the resolver's
  identity and version MUST appear in the Decision Record. *Check:* replay
  with the resolver removed changes the output; replay with the resolver
  unchanged is byte-identical.

### 5.2 Closed predicate vocabulary, or `unmapped`

Extraction output maps into a **fixed predicate vocabulary** owned by the
rulebook (the predicates the rules can consume). A statement that does not fit
is recorded as `unmapped`, with its pointers.

`unmapped` is two things at once:

1. an **abstention**: the core cannot use it, so it contributes nothing and
   cannot cause a hallucinated conclusion;
2. a **candidate rule**: a reviewer or a rule-authoring pass can inspect the
   unmapped queue and add a predicate or rule. Each such addition permanently
   moves a class of reasoning out of models and into the engine (section 7).

- **Requirement 5.2-R1.** The extractor's output schema MUST reject any
  predicate name not in the vocabulary version recorded in the request.
  *Check:* a schema test feeds an out-of-vocabulary predicate and asserts it
  is rewritten to `unmapped`, never passed through.
- **Requirement 5.2-R2.** The unmapped rate is a reported metric (section 13).

### 5.3 Unavoidable judgment is a fact at its own trust tier

Some inputs require judgment ("the patient seems to be describing chest
pain"). The extractor must not smuggle that judgment into the decision. It
records the judgment **as a fact at its own trust tier**, citing:

- the input bytes it judged, and
- the producer's identity: for a model, `model_id` plus weights hash and
  prompt hash; for a human, a reviewer id.

Today the repo has two trust-tier enums with different shapes.
`logic-engine/src/provenance.rs` defines `TrustTier` as `Consensus <
Authoritative < Empirical < Inferred < Unattributed`, with `Inferred`
documented as "derived by an LLM or by a knowledge engineer from training
data, not from an external citation." The adjudication connector
(`adjudication-connector/src/lib.rs`) defines a different `TrustTier`:
`Tentative`, `Reviewed`, `Authoritative`, mapped from the rulebook's trust.
This spec needs a third axis, **who produced the fact**, which neither enum
encodes. Section 8.3 therefore puts `producer` in the record and leaves the
tier vocabulary reconciliation to Open Question Q3. For this spec, a
judgment fact is at tier `Inferred` (model) or a new `ReviewerJudged` tier
(human), both strictly below `Authoritative`.

- **Requirement 5.3-R1.** Every claim MUST name a producer. A claim with no
  producer is rejected at log append time. *Check:* log-append unit test.
- **Requirement 5.3-R2.** A rule MAY demand a minimum tier for a premise.
  Where a premise is available only at a tier below the demanded one, the
  engine returns a typed abstention (`premise_below_required_tier`), not a
  verdict. *Check:* engine test with a rule requiring `Authoritative` and a
  fact at `Inferred`.
- **Requirement 5.3-R3.** `trust_tier` MUST be derived at append time from
  the `ProducerRecord` kind and a registry policy (section 8A.2; a static reviewed config in P1). A claim whose
  declared tier exceeds what its producer kind may hold is rejected. *Check:*
  negative control: a `large_llm` claim declaring `Authoritative` is
  rejected at append and at replay.
- **Requirement 5.3-R4.** `Authoritative` is assignable only to claims whose
  pointers all resolve into inputs registered as authoritative sources
  (`source_registration`, 8A.4), never to model output or human judgment.
  *Check:* negative control: an `Authoritative` claim pointing into an
  unregistered input is rejected.

### 5.4 Pointers: admissible span, not merely matching bytes

Every copied value carries byte-range pointers. Two checks apply, and the
second is the new one.

1. **Byte match.** The bytes at `(input_hash, start, end)` equal the claimed
   value. This is the check ADJ57 section 2 L0 describes for the CAS (`cite()`
   rejects a quote not literally present) and the check `adj-verify` performs
   against SHA-256-pinned snapshots (`adj-lang-cli/src/bin/adj-verify.rs`,
   via `logic_engine::ContentHash` and `SnapshotStore`).
2. **Admissibility.** The span lies in a region of the input where this
   predicate slot may take this value. Example: a dose of "5 mg" cited from
   a sentence about a *previous* medication matches the bytes but is not an
   admissible source for the *current* dose.

The reason for the second check is the ADJ102 finding: copy-by-construction
(the model emits a pointer instead of retyping the value) removes
transcription errors but hides a new failure, "right character cited to the
wrong place," at roughly 3% on long values. Byte-match verification passes
these, because the bytes do match. Only an admissibility check catches them.

Admissibility is defined by a **slot grammar** stored with the vocabulary: for
each predicate slot, a deterministic classifier over the span and its
surrounding structure (section, sentence role, negation scope, table column,
or a declared anchor pattern). It is a CPU function. It is allowed to be
conservative: a span it cannot classify is `inadmissible_unresolved`, which
abstains rather than accepts.

- **Requirement 5.4-R1.** The verifier MUST reject a claim whose pointer
  bytes match but whose span is not admissible for the slot. *Check:* a
  negative-control corpus of wrong-place citations (bytes match, span wrong),
  built from ADJ102's failure cases; the verifier's detection rate over it is
  reported, and a verifier that checks bytes only must fail the suite.
- **Requirement 5.4-R2.** The invalid-citation rate (byte mismatch plus
  inadmissible) is a reported metric. *Check:* metric computed in the replay
  report (section 13).
- **Requirement 5.4-R3.** The verifier is in the core: it reads the input by
  hash through an injected store and holds no other authority.
- **Requirement 5.4-R4.** Documentation and reports MUST state that pointer
  and admissibility checks establish **provenance and position only, not
  truthfulness**: a forged but well-formed value inside an uploaded document
  passes. Truth is bounded by tiers (5.3-R3, 5.3-R4, 5.5-R3), not by
  pointers. *Check:* the report template contains this statement; a
  forged-value fixture passes the verifier and is stopped only by the tier
  requirement. *Negative control:* the same forged value inside a source that
  **is** registered authoritative is NOT stopped, which shows that source
  registration (8A.4), not the pointer check, is the real trust anchor.

### 5.5 Untrusted inputs, omission and escalation abuse

The verifier sees only claims that are present, so it cannot detect an
omitted conflicting claim or an over-claim. Attacker-controlled input can also
steer the weaker path or force costly escalation.

- **Requirement 5.5-R1.** The model channel presents documents as delimited
  data under a fixed system prompt. The model itself has no tools; the only
  authority involved is the T2 capability, which is held by the edge wrapper
  (not the model) and whose only effect is to return claims. *Check:* the
  prompt template is hashed into `prompt_hash`; a static test confirms the
  wrapper exposes no tool, fetch or write path to the model; an injection
  fixture cannot cause a fetch.
- **Requirement 5.5-R2.** For each **decision-critical slot** (declared in
  the vocabulary), a claim MUST be independently confirmed by one of: (i) a
  deterministic T0 anchor; (ii) a T1 whose training manifest excludes the
  labels of the claim under test (checked by manifest membership of the
  claim's input hash); (iii) a second T1 with a distinct training manifest and
  data lineage; or (iv) a T3 human review of **that specific claim**. T1
  agreement counts only under (ii) or (iii), because a T1 distilled from T2
  output shares its errors. **A sampled T3 review never counts as
  confirmation**: sampling is an audit of the process (it estimates an error
  rate) and says nothing about the unsampled claims, so it MUST NOT be used to
  clear a claim. *Check:* a claim outside the sample is not treated as
  confirmed; a fixture that routes a decision-critical claim through only
  sampled review abstains.
  Independence under (ii) and (iii) is counted over **sources**, not documents:
  near-duplicate documents (for example, shared shingles above a stated
  threshold) count as **one** source, so a copied document cannot supply its
  own corroboration. *Check:* two near-duplicate uploads confirm nothing.
  *Residual risk:* shingle-based near-duplicate detection is evaded by
  paraphrase. For decision-critical claims, prefer independence grounded in
  **registered source identity** (8A.4): confirmation from two distinct
  registered sources, not from two documents that merely look different.
  Disagreement yields `unresolved_conflict`. A claim that is **T2-only**
  yields a `needs_independent_confirmation` escalation to T3 (an escalation
  trigger, section 6.1), not an abstention loop. If T3 **capacity** is
  exhausted the decision abstains with the typed reason `t3_capacity_exhausted`
  (distinct from a per-principal `escalation_budget_exceeded`); it is **never**
  silently downgraded to a lower tier or accepted unconfirmed. *Checks:*
  fixtures for an omitted claim and an over-claim yield `unresolved_conflict`;
  a T2-only critical claim produces a T3 escalation and no abstention; a T1
  trained on the claim's own label is rejected as confirmation.
- **Requirement 5.5-R3.** Claims sourced only from lower-provenance documents
  (for example user-uploaded material) are tiered accordingly, and high-stakes
  rules MUST demand a minimum tier from trusted sources (5.3-R2). *Check:*
  engine test: a verdict resting only on an uploaded-document claim abstains
  with `premise_below_required_tier`.
- **Requirement 5.5-R4.** Escalation budgets are keyed on an **authenticated
  principal** (never a self-declared submitter id), with global and per-tenant
  ceilings above them. An exhausted budget yields the typed abstention
  `escalation_budget_exceeded`, marked **retryable**: a later retry that
  succeeds appends a superseding `DecisionRecord` (`supersedes` set), leaving
  the abstention in the log. The rate of forced `unresolved_conflict`
  abstentions per input source is reported (section 13), because an attacker
  can inject a conflicting document into another party's decision. *Check:* a
  flood fixture exhausts one principal's budget without affecting another's;
  the retry path produces a superseding record; an injected-conflict fixture
  shows up in the per-source rate.

## 6. The cascade

### 6.1 Tiers

| Tier | Producer | Output shape | Cost class | Deterministic? |
|---|---|---|---|---|
| T0 | Deterministic lookup / retrieval (exact match, regex anchored to the slot grammar, table lookup, CAS retrieval) | Claim with pointers | CPU, microseconds | Yes, by construction |
| T1 | Small CPU extractor: encoder-only or constrained decoding, emitting pointers, spans and labels from the closed vocabulary; integer-quantized | Claim with pointers, plus a confidence | CPU, milliseconds | Yes, with integer inference (section 9) |
| T2 | Large LLM | Claim with pointers, judgment facts | GPU, seconds, expensive | No; made deterministic by recording |
| T3 | Human reviewer | Claim or judgment fact, signed | Human time | No; made deterministic by recording |

A tier answers or escalates. It escalates on exactly these four triggers:

1. **Low confidence**, below a per-slot threshold stored in the cascade
   config.
2. **Unmapped concept**: the content does not fit the vocabulary.
3. **Conflict**: the tier's output disagrees with another claim in a way the
   precedence rules cannot resolve (for instance a T1 claim contradicting a
   higher-trust recorded claim).
4. **Needs independent confirmation**: a decision-critical slot whose only
   claim is T2-produced (5.5-R2); the escalation target is T3.

Confidence is advisory: it MAY cause escalation (trigger 1) but MUST NOT
suppress triggers 2 to 4 (**Requirement 6.1-R1**; *check:* a
high-confidence claim on an unmapped concept or a conflict still
escalates).

Escalation is a recorded event with its trigger, so that a later audit can
see why a given decision cost a GPU call.

### 6.2 The primary cost metric

> **Escalation rate** (decisions that reached T2 or T3, over all decisions)
> is the primary cost metric of this architecture.

Everything else, including CPU share of compute, is a consequence. A system
with a 5% escalation rate and a fixed cost per escalation has a cost per
decision dominated by a number that the ratchet (section 6.4) drives down.

- **Requirement 6.2-R1.** The cascade MUST log, per decision, the tier that
  produced each claim and every escalation trigger. *Check:* a golden-log test
  asserts the fields; the escalation rate is derived by a pure function of the
  log, so any reviewer can recompute it.
- **Requirement 6.2-R2.** Cost per decision is reported split into CPU and GPU
  seconds and, where available, currency, using measurements recorded at the
  edge (clock injected, section 10).

### 6.3 Why a small extractor can be both cheap and replayable

T1 outputs pointers, spans and labels: a small closed output space. That
choice is what makes encoder-only models and constrained decoding viable and
makes integer quantization tractable. The extractor does not generate free
text, so there is no sampling to nail down, and the output is checkable by the
section 5.4 verifier regardless of how the extractor computed it. A wrong T1
output is caught by the same checker that catches a wrong T2 output.

### 6.4 The ratchet

Each escalated T2/T3 output is a candidate labeled example (input span,
vocabulary label, producer). "Verified" in section 5.4 means provenance and
position only, so a forged but well-formed value from an attacker's document
could otherwise become a training label. The ratchet therefore has these
properties:

- **Trusted labels only (6.4-R1).** Distillation labels come only from claims
  whose pointer sources are trusted inputs (registered authoritative, or
  reviewer-confirmed), never from user-uploaded documents alone. *Check:* a
  poisoned-label fixture (a forged value in an uploaded document) is excluded
  from the training set, and the exclusion is logged.
- **Gated (6.4-R2).** A new T1 is a model retrain, correction kind (c) in
  section 11, and ships only after the full-corpus replay diff is reviewed.
- **Measured on accuracy as well as cost (6.4-R3).** Retrain acceptance
  requires the escalation rate on a held-out set to fall **and** a labelled
  accuracy/error-rate gate to hold, because a backdoored T1 can lower
  escalation by confidently emitting wrong claims. *Check:* a poisoned-label
  negative control (a T1 trained with a backdoor that lowers escalation)
  MUST be rejected by the accuracy gate.
- **Recorded (6.4-R4).** The new T1's training-run manifest hash, including
  the label-source list, is part of every future claim it produces.

Rules work as a second ratchet. Each unmapped concept that becomes a
predicate, and each reviewer-approved rule, moves reasoning from T2 to the
engine permanently, with its own citation.

## 7. The core: the ADJ rule engine and typed abstention

The reasoning step is the existing engine. The relevant properties, each
stated against code that exists:

- Rules and facts carry provenance. `logic-engine/src/provenance.rs` defines
  `Provenance`, `Citation`, `Quote`, `VerbatimSpan`, `ContentHash` and
  `TrustTier`; `adjudication-connector/src/lib.rs` carries
  `ClauseProvenance` (source rulebook id plus trust tier) per lowered clause.
- Answers have proof structure. `logic-engine/src/proof_dag.rs` defines
  `ProofStep`, `Proof` and `ProofDAG` with `all_fact_ids` and `all_rule_ids`.
  That pair is exactly what the dependency index (section 9) needs.
- Proofs can be re-executed. `adj-lang-cli/src/bin/adj-verify.rs` re-unifies
  facts and rules, re-runs negated subgoals, re-multiplies log-odds and checks
  quoted spans against pinned snapshots, without any network or model
  (its module comment states "No network access, by construction").
- Source disputes are surfaced rather than silently resolved.
  `adjudication-pipeline/src/lib.rs` defines `DisputedAnswer`,
  `DisputeCandidate` and `ResolutionRequirement`.
- Precedence is specified: ADJ73 defines named-tier defeasible precedence.

**Abstention means no proof.** The engine never fabricates a conclusion. When
no proof exists the output is a *typed abstention* with a reason from a closed
set, at minimum:

| Reason | Meaning |
|---|---|
| `no_applicable_rule` | the vocabulary and facts are fine, no rule covers the case |
| `missing_premise` | a rule applies but a required premise has no admissible claim |
| `unmapped_input` | relevant input was recorded as `unmapped` |
| `premise_below_required_tier` | a premise exists only below the tier a rule demands |
| `unresolved_conflict` | conflicting claims with no applicable precedence rule (a `disputed` answer), or a decision-critical slot lacking independent agreement (5.5-R2) |
| `invalid_citation` | the pointer verifier rejected a premise |
| `escalation_budget_exceeded` | escalation was needed but the per-principal, per-tenant or global budget is exhausted; retryable via a superseding record (5.5-R4) |
| `t3_capacity_exhausted` | a decision-critical claim needs a T3 review and reviewer capacity is exhausted; never a silent downgrade (5.5-R2) |
| `payload_erased` | a needed payload was crypto-erased (section 8A.5); a fresh query degrades to this, never to a guess |

Typed abstention is what makes "abstention is far better than hallucination"
operational: an abstention is a normal, countable, auditable output with a
reason, and the reason feeds the unmapped/rule-authoring queue.

- **Requirement 7-R1.** The engine MUST have fixed evaluation order: clause
  order is the order in the rulebook version, with no iteration over a
  hash-ordered collection affecting results, answer ordering, or proof-tree
  shape. *Check:* the same program evaluated 1000 times with a shuffled
  hasher seed and shuffled input-claim order yields byte-identical Decision
  Records (a property test; see ADJ-VER-adoption-roadmap S3 for the property
  lane). Shuffled-seed runs are **testing evidence, not proof** of the
  universal claim (CLAUDE.md rule 19); a stronger tier (differential
  engine, proof) is tracked in the VER roadmap.
- **Requirement 7-R2.** Every abstention MUST carry a reason from the closed
  set and the identifiers of the claims or rules involved. *Check:* schema
  test; an abstention with an empty reason fails validation.

## 8. The record format

### 8.1 Properties

The log is **append-only** and **content-addressed**: each record is stored
under the SHA-256 of its canonical serialization, and each record names the
hashes of the records it depends on (a Merkle DAG). Nothing is edited in place.
A correction is a new record that supersedes by reference (section 11).

Canonical serialization: UTF-8 JSON with sorted keys, no insignificant
whitespace, integers only for anything numeric that influences a decision
(fixed-point or rational for probabilities, consistent with
[ADJ-NUMERIC-SUBSTRATE](ADJ-NUMERIC-SUBSTRATE.md) and
[ADJ-EXACT-NUMBERS](ADJ-EXACT-NUMBERS.md)), so that two machines produce the
same bytes for the same record.

Hash choice matters. `llm-cache/src/lib.rs` keys its on-disk entries by an
FNV-1a 64-bit fingerprint of `model | prompt_hash [| schema_name]`. That is
fine for a performance cache and unacceptable as an identity: it is not
collision-resistant. The record log MUST use SHA-256 throughout, as `adj-verify`'s
snapshots already do (files named by lowercase SHA-256 hex). The llm-cache
may continue to exist as a latency optimization; it is not the record.

**Canonicalization and identity (all MUST):**

- **8.1-R1.** Canonical form is RFC 8785 (JCS). Parsers MUST reject duplicate
  object keys and MUST preserve string bytes exactly (no Unicode
  normalization). *Check:* duplicate-key and normalization-variant fixtures
  are rejected or hash differently; cross-machine golden bytes.
- **8.1-R2.** Record id = SHA-256 over the domain-separation prefix
  `adj:<record-kind>:v<schema>\0` followed by the canonical form **with `id`
  and any signature fields (`author_sig`, `approver_sig`, `sig`) omitted**
  (including them would be circular, and signatures must not change identity). *Check:*
  the same body under two record kinds yields different ids.
- **8.1-R3.** Claims are addressed by their own content hash
  (`sha256:...`), never by position such as `...#0`. *Check:* reordering a
  record's claims does not change any premise reference.
- **8.1-R4.** Append and replay MUST reject any record whose recomputed id
  differs from its stored id. *Check:* flip one byte of any stored record;
  both fail.

### 8.2 Record kinds

```text
InputRecord        -- bytes of a source, interned once (the CAS of ADJ57 L0)
ProducerRecord     -- a registered producer identity (model, reviewer, fetcher)
ExtractionRecord   -- one producer call: inputs, output claims with pointers
DecisionRecord     -- one deterministic evaluation: premises, engine, proof, output
CorrectionRecord   -- a signed override, rule fix, or model-retrain approval
ReplayReport       -- a verification result, signed by the replay principal
ReuseRecord        -- a cache hit: { original_extraction_id, reuse_key,
                      requester_context_hash }; see 15.5-R1
CheckpointRecord   -- signed, sequenced anchor of the log tree root (8A.1)
RegistryRecord     -- person, key, role, scope, producer, revocation (8A.2)
ErasureRecord      -- logged, two-person crypto-erasure of a payload (8A.5)
CorpusRecord       -- registered corpus membership and manifest hash (11.4)
```

### 8.3 Fields

**ProducerRecord**

| Field | Meaning |
|---|---|
| `kind` | `large_llm`, `small_model`, `human`, `fetch`, `deterministic` |
| `model_id` | vendor-visible model name (LLM, small model) |
| `weights_hash` | SHA-256 of the weights (in-house) or the provider's version string, stated as unverifiable when only a string is available |
| `prompt_hash` | SHA-256 of the exact bytes sent to the model (rendered, not the template) |
| `code_hash` | SHA-256 of the extractor wrapper code (the thing that turns a model response into claims) |
| `training_manifest_hash` | SHA-256 of the training-run manifest, in-house models only (data hashes, seeds, optimizer config, code hash) |
| `numerics` | precision, quantization scheme, thread count, runtime and library versions (section 9) |
| `reviewer_id` | for `human`, a pseudonymous registry id (8A.5-R1); credentials live outside the log |

For hosted third-party models the weights are not hashable. The record states
that explicitly (`weights_hash: null, weights_attestation: "provider-version-string"`)
rather than inventing a hash. A producer MUST NOT self-declare its attestation
level: the level is assigned by the producer registry (8A.2) from how the
producer was onboarded, and a record whose declared level exceeds the
registry's is rejected (**8.3-R1**; *check:* negative control). Producers are registered, and revoked, by `RegistryRecord` (8A.4). This is the honest form of "determinism by
recording, not re-execution."

**ExtractionRecord**

| Field | Meaning |
|---|---|
| `id` | per 8.1-R2 |
| `inputs` | list of `input_hash` (the bytes the producer saw) |
| `producer` | `ProducerRecord` hash |
| `tier` | `T0`, `T1`, `T2`, `T3` |
| `escalated_from` | previous `ExtractionRecord` hash, and the trigger, if any |
| `raw_output_hash` | SHA-256 of the producer's raw response; the bytes live in the erasable CAS (8A.5) and are retained only as the Q9 policy allows |
| `claims` | list of claims, below |
| `vocabulary_version` | hash of the predicate vocabulary used |
| `recorded_at` | timestamp from an injected clock, informational only; never a premise |

**Claim**

| Field | Meaning |
|---|---|
| `predicate` | from the vocabulary, or `unmapped` |
| `args` | values; each copied value has a pointer. Personal data is held by `payload_ref` to an erasable payload, never inline (8A.5-R1) |
| `pointers` | list of `{input_hash, start, end}` |
| `trust_tier` | derived at append (5.3-R3), not declared |
| `confidence` | integer basis points, advisory; used for escalation only (6.1-R1), never as an engine premise |
| `verdict_of_verifier` | `ok`, `byte_mismatch`, `inadmissible`, `inadmissible_unresolved` |

**DecisionRecord**

| Field | Meaning |
|---|---|
| `id` | per 8.1-R2 |
| `question` | the query term |
| `premises` | the exact set of claim content hashes consumed (the dependency index source) |
| `rulebook_version`, `engine_version` | hashes of the rulebook and the evaluating binary |
| `precedence_policy` | hash |
| `output` | answer, or typed abstention with reason |
| `proof` | the proof tree (section 9), or the absence proof for an abstention |
| `supersedes` | previous `DecisionRecord` hash, if this is a re-derivation after a correction or a retry of a retryable abstention |
| `considered_digests` | the per-case Merkle root defined in 8.3.1, the input to the incremental gate (11.1) |
| `correction_ref` | for a decision derived after a correction, the correction's **intent digest** (8A.3-R3) |

**CorrectionRecord**

| Field | Meaning |
|---|---|
| `kind` | `fact_override`, `rule_fix`, `model_retrain`, `corpus_exclusion`, `source_registration` |
| `target` | claim hash / rule id / producer id / input hash |
| `new_value` | replacement claim, rule version, producer record, or source registration |
| `citation` | pointers or a `payload_ref` to the reviewer rationale (rejected if absent) |
| `base_checkpoint_hash`, `base_sequence` | the log state the approver reviewed (8A.3-R2) |
| `approval_epoch` | integer, strictly increasing per `kind` and `target` (8A.3-R4) |
| `predicted_blast_radius_hash` | SHA-256 of the sorted predicted decision-id list |
| `post_apply_set_hash` | hash of the sorted list of the **new** DecisionRecord bodies (8A.3-R3) |
| `candidate_head_hash`, `corpus_manifest_hash` | `model_retrain` only |
| `author_sig`, `approver_sig` | per 8A.3-R1 |

#### 8.3.1 `considered_digests`: scope and encoding

`considered_digests` answers one question: *which parts of the world did this
one case actually read, and what did each look like when it read them?* It is
the contract the incremental gate (11.1) relies on, so its scope is stated
exactly.

- **8.3.1-R1 (per case).** It is computed per `DecisionRecord` (one case), not
  per corpus. Recorded default: per-case scope with slice-level digests (Q15).
- **8.3.1-R2 (what is covered).** It covers, as separate **slices**: the
  selection function and its version id; the slice of the precedence policy the
  case consulted; the slice of the vocabulary the case consulted; the slice of
  the verifier configuration (slot grammars) the case consulted; the slice of
  the tier policy the case consulted; and, for every predicate the derivation
  consulted including failed branches, the claim set and rule set of that
  predicate. Slices are digested at slice level, never as the whole-version
  hash, so an edit to an unrelated vocabulary entry does not flag every case.
- **8.3.1-R3 (leaves and root).** Each slice yields a leaf
  `(slice-id, digest)`. Leaves are sorted by `slice-id` (byte order) and
  combined as an RFC 6962-style Merkle root. The record stores the root and the
  leaf list, and **both are covered by the record hash** (8.1-R2). Before using
  a case's digests, the gate recomputes the Merkle root from the stored leaf
  list and compares it with the stored root, and **rejects on a mismatch**.
  *Check:* a record whose leaf list was edited while the root was left alone is
  rejected by the gate.
- **8.3.1-R4 (empty set).** A slice the case did not consult is **absent**, not
  represented by a zero digest. An empty set that *was* consulted (a predicate
  with no claims, which matters for abstentions) has the explicit canonical
  digest `SHA-256("adj:empty-set:v1\0" || slice-id)`, so "consulted and empty"
  and "not consulted" never collide. *Check:* a case consulting an empty
  predicate flags when a claim for it appears; a case that never consulted it
  does not.
- **8.3.1-R5 (what recomputation does and does not verify).** The replay
  principal recomputes the digest of every **listed** leaf (11.1-R8); the
  engine's own report is not trusted alone for those values. Recomputation
  verifies only the *values* of the listed leaves. It **cannot detect an omitted
  slice id**: a case that consulted a slice and failed to list it looks
  complete. Completeness therefore rests on (i) the sampled full re-run of
  untouched cases (11.1-R8, with its unpredictable seed) and (ii) the
  maximum-interval full replay (11.1-R9). Both re-runs MUST compare the
  **re-derived outputs** with the recorded ones, re-deriving every decision not
  yet superseded against the **current (or candidate) log state**, not the
  state at which it was first derived: comparing leaf lists alone, or replaying
  the old state, repeats the omission, because a second run of the same engine leaves out the
  same slice. Two kinds of decision
  are expected not to re-derive, and are not mismatches: those whose payload was
  erased, which keep their stored output (8A.5-R3), and those depending on an
  output of a revoked producer that is invalid (appended at or after
  `effective_from_sequence`) or non-reusable (suspect and past its review
  deadline) and that no correction has yet replaced (8A.4-R2). Every other
  decision depending on that producer, including one resting on a suspect
  output still inside its deadline, is compared as usual, though it may also be
  listed under `producer_revoked_dependency`. The same classes apply to the
  auditor's comparison (11.1-R11). The replay
  report MUST list and count them under their own classes (`verified_pre_erasure`,
  `payload_erased` or `unverified_erased` for erasure, and
  `producer_revoked_dependency`), verifying each
  classification from the log, never taking it from the engine. Any other
  difference is a mismatch. *Check:* a fixture engine omits one consulted slice and a
  correction changes that slice so that a decision's output changes; the listed
  leaves still match, and the full replay detects it **through the output
  difference**. The sampled re-run detects it with a probability that is
  reported, not assumed. An omission whose change alters no output is not
  detected by this check.
  Under `single_impl_replay` (11.1-R10) the recomputation shares code and
  assumptions with the engine and is **not independent** of it.
  *Optional:* record the consulted-slice set from a separately built,
  instrumented engine and compare it with the listed set; this narrows the
  omission window but is not required.
  *Residual risk:* an omitted slice can go undetected for at most `N`
  corrections or `T` days (the 11.1-R9 bound), and any decision rendered stale
  in that window is repaired by the re-verification after detection.

### 8.4 A concrete example

Abbreviated; hashes shortened for reading. Three records for one decision:
an extraction that read a message and a policy document, the decision, and
the correction that later changed it.

```json
{
  "record": "ExtractionRecord",
  "id": "sha256:9c1e...a4",
  "inputs": ["sha256:51f0...12", "sha256:be77...e9"],
  "tier": "T1",
  "producer": {
    "kind": "small_model",
    "model_id": "adj-span-extractor-3",
    "weights_hash": "sha256:7d20...0b",
    "prompt_hash": "sha256:aa09...33",
    "code_hash": "sha256:1f6c...c8",
    "training_manifest_hash": "sha256:03de...71",
    "numerics": {"dtype": "int8", "scheme": "per-channel-symmetric",
                 "threads": 1, "runtime": "adj-int-infer 0.4.0"}
  },
  "vocabulary_version": "sha256:c2a8...5e",
  "claims": [
    {
      "predicate": "item_quantity",
      "args": [{"value": "150", "unit": "ml",
                "pointers": [{"input_hash": "sha256:51f0...12", "start": 412, "end": 415}]}],
      "trust_tier": "Inferred",
      "confidence_bp": 9420,
      "verdict_of_verifier": "ok"
    },
    {
      "predicate": "unmapped",
      "args": [{"text": "carrying it for a friend",
                "pointers": [{"input_hash": "sha256:51f0...12", "start": 430, "end": 454}]}],
      "trust_tier": "Inferred",
      "verdict_of_verifier": "ok"
    }
  ]
}
```

```json
{
  "record": "DecisionRecord",
  "id": "sha256:e5b3...07",
  "question": "permitted_in_carry_on(item_17)",
  "premises": ["sha256:5b19...e2", "sha256:3a90...6d"],
  "rulebook_version": "sha256:44b1...9f",
  "engine_version": "sha256:b8e2...10",
  "precedence_policy": "sha256:6a7c...22",
  "output": {"kind": "answer", "value": "no",
             "reason_rule": "liquids_over_100ml_prohibited"},
  "proof": {
    "steps": [
      {"depth": 0, "goal": "permitted_in_carry_on(item_17)", "origin": "rule:r_liquid_limit"},
      {"depth": 1, "goal": "item_quantity(item_17, 150, ml)", "origin": "claim:5b19...e2"},
      {"depth": 1, "goal": "gt(150, 100)", "origin": "builtin:int_compare"}
    ]
  },
  "supersedes": null
}
```

```json
{
  "record": "CorrectionRecord",
  "id": "sha256:2d44...c1",
  "kind": "fact_override",
  "target": "sha256:5b19...e2",
  "new_value": {"predicate": "item_quantity",
                "args": [{"value": "15", "unit": "ml",
                          "pointers": [{"input_hash": "sha256:51f0...12", "start": 412, "end": 414}]}],
                "trust_tier": "ReviewerJudged"},
  "citation": {"pointers": [{"input_hash": "sha256:51f0...12", "start": 405, "end": 420}],
               "rationale": "digit 0 belongs to the next token"},
  "base_checkpoint_hash": "sha256:7e02...a9",
  "base_sequence": 48211,
  "predicted_blast_radius_hash": "sha256:f410...3b",
  "post_apply_set_hash": "sha256:08ac...d6",
  "author_sig": {"key_id": "key:r-0041-a", "sig": "..."},
  "approver_sig": {"key_id": "key:r-0007-a", "sig": "..."}
}
```

The correction's blast radius is derived by the index in section
9, and the replay report verifies it afterwards (section 11.4).

### 8.5 Relation to ADJ07, ADJ08 and the existing trail

`adjudication-audit-trail/src/lib.rs` already defines `AuditTrail` (schema
`ADJ07-v1`) with `documents`, `ir_nodes`, `checker_results`, `dialogue`,
`engine_artifacts` and a `Configuration` of `VersionedComponent` entries
(each a name, version and config map) for the extractor, renderer, NLI,
adversary and judge models. Three gaps relative to this spec:

1. `VersionedComponent` carries a name and version, not weights, prompt or
   code hashes, nor a training manifest. The `ProducerRecord` above
   subsumes it.
2. The trail is one document per adjudication, not a content-addressed DAG
   shared across decisions, so it cannot express "this input was read once
   and used by 10,000 decisions" or index premises across decisions.
3. The trail has no correction kind and no signature fields.

The expectation is that the new record schema is an **additive successor**
(`ADJ07-v2` or a sibling schema), with a documented lossless conversion from
`ADJ07-v1` trails, rather than a rewrite. This is Open Question Q4.

ADJ08's replay modes map onto this design as follows. ADJ08 defines replay
scopes `Full`, `EngineOnly` and `CheckersOnly`, and states that `EngineOnly`
"is the fastest and most determinic replay (no LLM calls)" while `Full` "is
the most thorough but slowest and most non-deterministic." Under this
architecture the distinction collapses: **`Full` replay is defined as reading
the recorded ExtractionRecords**, so it makes no model call and is exactly as
deterministic as `EngineOnly`. A separate `Reproduce` mode (re-invoke the
producer, compare against the record) remains useful as a *producer
regression test* but is never an audit replay, requires different
capabilities (section 10), and needs the raw response, so it is unavailable
where the raw response was not retained or was erased (8A.5). ADJ08's treatment of `User` and `Expert` dialogue
turns ("replayed from the recorded responses") is the pattern generalized to
all producers.

ADJ08's "Configuration Drift" rules (component version drift, prompt drift,
rule corpus drift, "a replay must be explicit about what changed") remain in
force; under this design drift is detected by hash inequality on the
`ProducerRecord`, `rulebook_version` and `engine_version` fields rather than
by comparing version strings.

The SHA-256-pinned quotes in `adj-verify` are the **atomic case** of this
format: a quote is a pointer into a hash-pinned snapshot, verified offline
through `SnapshotStore`. This spec generalizes that from "quotes in a rulebook"
to "every extracted claim."

## 8A. Trust anchoring: the authenticated log, registry, signatures and erasure

> This section holds the protocol that makes the record log tamper-evident and
> its corrections attributable. It is normative, but a reader who wants the
> architecture can skip to section 9. Capability use here is bounded by section
> 10.1: nothing in 8A grants replay a clock, a signing key, or any write path.

### 8A.1 Total order, checkpoints and consistency

Hash links between records form a DAG with no total order. A head hash over a
DAG commits only to that record's ancestors, so a record nothing depends on (a
`CorrectionRecord`, or a fork branch) could be dropped with no mismatch, and
"descendant of the latest checkpoint" is undefined. The log therefore keeps a
total append order in an authenticated append-only structure.

- **8A.1-R1.** Every record is appended to an RFC 6962-style Merkle tree over
  the append sequence. A `CheckpointRecord` carries `sequence`, `tree_size`,
  `prev_checkpoint_hash`, `head_hash` (the tree root) and `signer_key_id`, and
  is signed. The DAG links remain for dependency; the tree supplies order.
- **8A.1-R2.** Every record, including records no head depends on, MUST be
  provable by an inclusion proof against a checkpoint.
- **8A.1-R3.** The checkpoint signer MUST verify a consistency proof from the
  previous checkpoint before signing, and MUST refuse to sign a second head at
  the same `sequence`. A signer that signs whatever head it is shown would
  certify forks.
- **8A.1-R4.** Checkpoints are stored outside the log writer's authority (a
  separate principal, or an external transparency log or witness).
- **8A.1-R5.** Verification fails if the presented head has no consistency
  proof from the latest known checkpoint, if `sequence` or `tree_size`
  regresses, or if two heads exist at one sequence.
- **8A.1-R6.** Records after the last checkpoint are explicitly **unattested**;
  the checkpoint interval bounds the undetected-loss window, and reports state
  the unattested count.
- **8A.1-R7 (monitor).** A named **checkpoint monitor** principal, distinct
  from the writer and the signer, compares mirror and primary heads at least
  once per checkpoint interval, verifies consistency proofs, and refuses or
  alerts on any inconsistent head. *Check:* inject a mirror/primary divergence;
  it is detected within one interval.
- *Checks (each MUST fail verification):* drop a non-ancestor
  `CorrectionRecord` before a checkpoint (the inclusion proof for it, or the
  tree size, fails); present a head with no consistency proof; send two signing
  requests for one sequence; truncate the tail; roll back to an older valid
  checkpoint; present a fork.

**BLOCKED** on Q5 and Q11. *Safe default:* signer and monitor are principals
distinct from the writer; checkpoints are mirrored to a second location under a
third principal; detection is claimed only back to the last mirrored
checkpoint.

### 8A.2 The registry and its root of trust

The registry is the append-only, signed set of `RegistryRecord`s (persons,
keys, roles, scopes, producer registrations and ceilings, revocations). It is
stored in the same authenticated log, so it inherits 8A.1.

- **8A.2-R1 (who may change the registry).** Every `RegistryRecord` requires
  signatures from two **existing, distinct-person administrators**. One
  compromised administrator cannot mint a sock-puppet person to defeat
  two-person control.
- **8A.2-R2 (root).** A documented bootstrap ceremony creates the genesis
  administrators, with the root key held offline and used only for the
  genesis record and administrator-set rotation. *Check:* the ceremony script
  is part of the repo and its output verifies against the genesis record.
- **8A.2-R3 (validity by log position, never by clock).** A key's validity for
  a signature is evaluated at the **log position at which the signed record was
  appended** (its sequence under a checkpoint). Any timestamp field is
  informational. A revocation carries `effective_from_sequence`, which MAY be
  retroactive to the suspected compromise point. Signatures appended at or
  after that sequence are invalid. Corrections in the suspect window (after
  `effective_from_sequence`, before the revocation's own position) are listed
  as `suspect_correction` in the replay report and need re-review.
- **8A.2-R4 (complete history).** A replay's log range MUST always include the
  complete registry history and the checkpoint chain up to the head being
  verified (section 10.1). A scoped range that omits an applicable revocation
  is a verification failure.
- **8A.2-R5.** A correction is valid only if its author and approver signing
  keys resolve to **distinct persons**, hold the role (author or approver) for
  the correction's kind and target scope, and are valid under R3.
- **8A.2-R6 (rotation).** The checkpoint signer, the monitor and the replay
  principal rotate keys through the registry, with **overlapping validity**
  (the new key is registered and active before the old one stops signing). Old
  keys stay valid **for verifying past signatures** at the log positions where
  they were active, but not for new ones after rotation. *Check:* a signature
  made before rotation still verifies; a new signature under the retired key is
  rejected; rotation with a validity gap fails the registry check.
- *Negative controls (each MUST be rejected):* a back-dated signature (a
  claimed old position, appended late); a retroactive revocation applied to a
  correction in its suspect window; a sock-puppet person added by one
  administrator; registry history truncated out of the replay range; one person
  holding two keys; the wrong role; an unauthorized scope.

**BLOCKED** on Q5. *Safe default:* Ed25519 (or the repo's available signature
primitive); keys offline or HSM-backed, outside the log writer; one key per
person per role; at least three administrators.

### 8A.3 What a signature covers

- **8A.3-R1.** The record id and the signed digest are both computed over the
  canonical body with `id`, `author_sig` and `approver_sig` omitted, under the
  domain prefix (8.1-R2). The **author** signs the digest. The **approver**
  signs the digest together with the author's signature, so an approval cannot
  be moved onto a different authorship. *Check:* a signature copied onto an
  altered body, or an approval paired with a different author signature, fails.
- **8A.3-R2 (base state).** The correction carries `base_checkpoint_hash` and
  `base_sequence`, and is invalid against any other base. When the base
  changes (the log has advanced, or any input the approver reviewed differs),
  the existing approval is void: the change needs **re-approval** against the
  new base. The gate may be re-run to produce the new predicted list, but a
  signature never silently carries over. *Check:* apply a signed correction to a
  log state other than its base; it is rejected until re-approved (the
  time-of-check/time-of-use control).
- **8A.3-R3 (non-circular post-apply set).** `post_apply_set_hash` is the hash
  of the sorted list of the **new** `DecisionRecord` bodies. Those decisions
  reference the correction only by its **intent digest**, the digest over the
  correction body with `post_apply_set_hash` (and ids and signatures) also
  omitted. The correction record itself is excluded from the set. *Check:*
  recompute the set from the candidate log; a mutated decision body changes
  `post_apply_set_hash` and invalidates the approval.
- **8A.3-R4 (intent digest resolves uniquely).** A `correction_ref` MUST
  resolve to exactly one valid correction (valid under 8A.2-R5 and 8A.3-R1 to
  R3). If it resolves to none, to more than one, or to an invalid one, the
  referencing decision is rejected with the error `unauthorized_correction_ref`.
  *Check:* a decision citing an unknown, duplicated or invalid-signature
  correction digest is rejected.
  Every new approval of a correction, including a re-approval against a new
  base (R2) and a resubmission after a rollback or withdrawal, carries a **new
  approval epoch**. The epoch is the `approval_epoch` field of the signed body
  and therefore part of the **intent digest**. The verifier, not the author,
  decides what it is compared with: the epoch MUST be **strictly greater** than
  every `approval_epoch` already logged for the same `kind` and `target`, so an
  old epoch cannot be replayed after a later one. *Checks:* resubmit a
  rolled-back correction with the same epoch; it is rejected. After epoch 3 is
  logged for a target, a correction of the same kind for it with epoch 2 is
  rejected, whatever its rationale or new value says.

### 8A.4 Registered sources and producers

- **8A.4-R1 (`source_registration`).** Registering an input as an authoritative
  source is a `CorrectionRecord` of kind `source_registration`: two-person under
  8A.2, with a registry scope per source class, pinned to the input's content
  hash, and listed in the replay report. A registered source's hash cannot
  change in place; a new version needs a new registration. *Checks:* a
  single-person registration; a registration outside the signer's source-class
  scope; and an in-place change to a registered input (new bytes, same name)
  MUST each be rejected.
- **8A.4-R2 (producer revocation).** A `RegistryRecord` that revokes a producer
  carries `effective_from_sequence` (possibly retroactive) and a **mandatory
  `suspected_from_sequence`** (the earliest position at which the producer may
  have been compromised; it defaults to the producer's registration position,
  so omission widens, never narrows, the suspect window). Outputs appended
  **at or after** `effective_from_sequence` are **invalid** (rejected). Outputs
  appended **before** it but at or after `suspected_from_sequence` are
  **suspect**: they remain in force until reviewed, but only until a **review
  deadline** (a registry parameter, Q16); after the deadline they become
  **non-reusable** (15.5-R1) and stay listed. Each suspect output is listed as
  `suspect_output`, and each
  dependent decision is listed as `producer_revoked_dependency` through the
  blast-radius protocol (11.1). Revocation also invalidates reuse of the
  producer's outputs (15.5-R1). Dependents are not rewritten automatically; they are corrected by
  explicit corrections. *Check:* revoke a producer retroactively; later outputs are rejected, earlier ones inside the suspect window are classified suspect, one past its review deadline stops being reusable, reuse fails and dependents
  are enumerated.

### 8A.5 Payloads, personal data and erasure

- **8A.5-R1.** Payload bytes (InputRecord contents, raw producer outputs) live
  in the CAS separately from the Merkle structure, referenced by hash.
  **Personal data is never inlined in hash-linked bodies**: claim argument
  values that are personal, correction rationales and reviewer names are held
  by `payload_ref` to an erasable payload, and reviewers appear in the log by
  pseudonymous registry id. *Check:* a lint over record bodies rejects
  fields flagged personal that are not `payload_ref`s.
- **8A.5-R2.** Erasure is a logged `ErasureRecord`, two-person under 8A.2, and
  bound to a legal-basis reference. A registry role `erasure_authority` is
  required; no other principal can order it. Erasure destroys the payload key.
- **8A.5-R3 (the original decision stays authoritative).** After erasure the
  stored `DecisionRecord` is unchanged and still verifies by hash. The replay
  report classifies each decision `verified_pre_erasure` (an earlier signed
  bit-exact replay report for it is in the log) or `payload_erased` (no prior
  report and the payload is gone). A fresh query that needs an erased payload
  yields the typed abstention `payload_erased`. *Check:* erase a payload; every
  hash still verifies, and dependents are classified, never silently re-derived.
- **8A.5-R3a (record before erasing).** Before an `ErasureRecord` is accepted,
  a signed replay report covering the affected decisions MUST already be in the
  log. If none exists, the decisions are classified `unverified_erased`, a
  distinct, weaker status than `verified_pre_erasure`, and appear in the report.
  `unverified_erased` decisions are **non-confirming** (they cannot satisfy
  5.5-R2), **non-reusable** (15.5-R1) and **excluded from `verified` counts**
  (section 13). *Check:* erase with no prior report; the status is
  `unverified_erased`, and the decision neither confirms a claim, nor is reused,
  nor appears in a `verified` metric.
- **8A.5-R4.** Replay's access to payload keys is an explicit scoped
  capability `read:payload-key(by hash)` (section 10.1), listed in its
  manifest. *Negative control:* a replay asking for a key outside its grant or
  for an erased key is denied.
- **8A.5-R5.** Low-entropy sensitive inputs use a keyed hash (HMAC), so the
  public hash cannot be used for guess-and-check linkage.
- **8A.5-R6 (Q9 default vs raw outputs).** Raw producer outputs
  (`raw_output_hash` payloads) are retained only as the Q9 policy allows.
  *Until Q9 is decided, the default is to retain no raw response beyond
  the claims,* which makes `Reproduce` mode (8.5) unavailable for that producer
  and leaves the claims, pointers and proofs as the audit record.

**BLOCKED** on Q9 (retention period, who holds `erasure_authority`, legal
bases), which MUST be resolved before P1.

## 9. Determinism requirements per layer

| Layer | Requirement | How it is checked |
|---|---|---|
| Rule engine | Fixed evaluation order; no hash-iteration nondeterminism (7-R1); no floats in decision-bearing arithmetic, or floats only with recorded, exact-reproducible semantics per ADJ-NUMERIC-SUBSTRATE | Shuffled-seed property test; byte-identical Decision Records across runs and across machines of different endianness/word size where available |
| Verifier and resolver | Pure functions of recorded inputs | Replay under a capability set with no host authority (section 10) |
| T1 small model, same machine | Fixed thread count, fixed reduction order, pinned runtime and library versions, recorded in `numerics` | Run the same input N times on one machine; outputs equal; a test that raises the thread count must be detected as a `numerics` mismatch, not silently accepted |
| T1 small model, across machines | **Integer inference required.** Float reductions are not associative across CPUs, SIMD widths and library builds, so cross-machine bit-exactness is claimed only for integer-only inference with a specified quantization scheme and rounding mode | Cross-machine golden test: identical logits (integers) and output on at least two CPU architectures |
| Large LLM | Determinism **by recording, not re-execution.** Hosted models do not promise reproducibility even at temperature 0; the record, not the model, is the source of truth | Replay never calls the model (section 10); an unrecorded call is a failure (section 15) |

ADJ-OVERVIEW invariant 5, "Determinism by default: every primitive uses
`temperature: 0.0`," is a useful cache-soundness assumption but is not what
this spec relies on. Temperature 0 on a hosted model is not a determinism
guarantee; the record is.

### 9.1 The dependency index

From each `DecisionRecord`'s proof, build an index:

```text
premise_id  ->  { decision_id, ... }        (which outputs consumed this claim)
rule_id     ->  { decision_id, ... }        (which outputs fired or relied on this rule)
```

Both come from data the proof structure already exposes: `ProofDAG::all_fact_ids`
and `all_rule_ids` in `logic-engine/src/proof_dag.rs`. Abstentions need an
index too. An abstention depends on the *absence* of a proof, so it records the
claims and rules that were *considered* (the failed-branch frontier), because a
new claim or rule can turn an abstention into an answer. This is the harder
half and is called out in the phases (section 14, P4) and Q6.

The structure is analogous to the repository's build tool: changed files map
to packages by path prefix, and `affected_nodes()` over the dependency graph
(`code/programs/go/build-tool/main.go`) yields exactly the packages to
rebuild, with `--force` as the full-rebuild fallback. Here "changed file" is a
changed claim, rule or producer, "package" is a decision, and the "force" mode
is the full-corpus replay.

- **Requirement 9.1-R1.** Given a changed premise or rule, the index MUST
  return a superset of the outputs that actually change on recomputation.
  *Check:* differential test: for random single-premise and single-rule
  mutations over a corpus, recompute the *entire* corpus and assert that
  `actual_changed` is a subset of `predicted`. A miss is a correctness bug
  in the index, and is the most important negative control in this spec.
  This corpus is **testing evidence, not proof**; the hard guarantee is the
  incremental digest gate in 11.1-R3, which compares every decision's
  recorded `considered_digests` and so does not trust the index.
- **Requirement 9.1-R2.** The index SHOULD be tight enough to be useful:
  collateral (predicted but unchanged) is a reported metric.
- **Requirement 9.1-R3.** Index entries MUST be keyed on content hashes of
  the premise and rule versions, not on names, so that a stale index cannot
  silently match a changed object (section 15, "stale caches keyed wrongly").
  *Check:* mutate a premise's content without changing its name and assert the
  index treats it as a different key.

## 10. Capabilities: replay cannot call out

Per CLAUDE.md rules 16 through 19, host services are injected through narrow
interfaces, declared in `required_capabilities.json`, and granted by explicit
bindings with the smallest scope. Applied here:

- A model API is a capability: `ModelCall { model_id, prompt_hash }`, scoped
  to the specific producers the cascade config names.
- A network fetch is a capability scoped to specific hosts and methods.
- Wall clocks and randomness are capabilities. The core takes no clock; it
  takes timestamps from the log. Producers take an injected clock for
  `recorded_at`, which is informational and never a premise.
- A human reviewer is a capability handed to the edge, not the core.

The repo's current state, against this design:

- `adjudication-pipeline/required_capabilities.json` declares
  `"capabilities": []` with justification "Pure orchestrator ... No I/O, no
  filesystem, no network." The core orchestration already holds no authority.
- `llm-gateway/src/lib.rs` defines `trait LlmClient: Send + Sync`, a seam where
  a model capability can be injected and attenuated. Provider crates
  (for example `llm-provider-ollama`) are the concrete bindings.
- `adj-verify` states it has "no HTTP client in this binary," and reads
  snapshots through the `SnapshotStore` trait it is handed.

### 10.1 Replay mode is a capability set with no model or network authority

> **Replay holds exactly `{read:log-segment(range), read:CAS(by hash),
> read:payload-key(by hash)}`, as attenuated, sealed handles (VER00 section
> 8.6.4), and no clock, randomness, signing, process, dynamic-loading,
> environment, network or model capability of any kind.**

- The `log-segment` range MUST always include the complete registry history and
  the checkpoint chain up to the head being verified (8A.2-R4); it is scoped to
  that and no more. Public keys come from the registry, which is log data, so
  no key-lookup capability is needed.
- Key validity is evaluated by log position (8A.2-R3), so replay needs no
  clock. Timestamps in records are data.
- `payload-key(by hash)` is scoped to the payload hashes the verified
  decisions reference (CLAUDE.md rule 18).
- **Signing is not a replay capability.** The sandboxed replay process emits
  report bytes. A separate **replay principal** holding the signing key,
  outside the sandbox, signs a report only after a schema validator accepts it.
  This signer is a trusted component and is listed as an assumption (15.10).

Because each layer can be defeated individually (rule 19), three independent
layers apply, each with a negative control that attempts the escape and MUST be
flagged:

1. **Interface and manifest.** The replay entry point accepts only the three
   handles; its `required_capabilities.json` lists only them. A signature
   convention alone is insufficient (transitive dependencies, globals, FFI or
   environment variables bypass it), so this layer is backed by layer 2.
   *Control:* a crate that adds a client parameter fails manifest consistency.
2. **Static analysis** (`ca-capability-analyzer`). Flags edges to HTTP
   clients, `LlmClient` implementors, clock and randomness sources, signing
   code, **and** process spawning, dynamic loading (`dlopen`), raw syscalls and
   FFI. *Control:* one negative-control crate per class; each must be flagged.
   An unresolved analysis is **not** a pass (rule 19); this applies to the
   15.3 and P3 gates.
3. **Observed sandbox** (`capability-os-sandbox`). All sockets denied (AF_UNIX
   included), no shared memory, no inherited file descriptors or credentials,
   under a seccomp allowlist. *Control:* a build that attempts a TCP connect, a
   Unix-socket connect, an inherited-fd read and an `execve` must each fail the
   job visibly.

- **10.1-R1.** The `ReplayReport` is signed by the replay principal, which is
  distinct from the log writer and every edge principal. Verifiers check the
  signature **and** the signer's registry role (`replay_principal`). *Check:* a
  report signed by the writer's key, or by a key without that role, is
  rejected.
  The signature attests **execution**, not only schema validity (11.1-R7).
- **10.1-R2.** Replay's inputs are verified against the checkpoint chain
  (8A.1) before use. *Check:* the 8A.1 negative controls run through the replay
  entry point.

The **edge** has the opposite scrutiny: T2 grants are the narrowest set that
works (one model id, one host, a call budget per decision), and every call
produces an `ExtractionRecord` or is a failure (15.3).

## 11. Corrections

A correction is a log entry: `CorrectionRecord`, attributed (signed), cited
(a correction with no pointer or rationale is rejected), and append-only. The
original records are never edited; the corrected decision is a new
`DecisionRecord` with `supersedes` set. This is the content-addressed analogue
of the repo's rule that files can always be recovered from git.

### 11.1 The correction protocol

For every kind, the system performs the same steps:

1. **Predict.** From the index (9.1), compute the predicted blast radius `P`.
2. **Show.** Present `P` with each decision's current and projected output,
   before applying anything.
3. **Approve.** The approver signs per 8A.3, covering `P`'s hash, the
   post-apply set hash and the base state.
4. **Apply** in a candidate log, then **gate** (below), then promote atomically.

**The gate: sound and cheap.** The owner's goal is a *local* cost to correct,
so the gate must not re-derive the corpus for every correction. It works from
the `considered_digests` each decision records (8.3).

- *(a) Hash-compare every decision.* For each decision, compare each stored
  `considered_digests` entry with the current digest of that predicate's claim
  and rule set in the candidate log. A decision with any differing entry is
  **flagged**; the flagged set `F` is computed from digests alone, with no index
  and no re-derivation.
- *(b) Re-derive only `F ∪ P`.* Re-derive these decisions in the candidate log.
  The actual changed set `C` is the decisions whose output differs.
- *(c) Require* `C ⊆ P_signed`, and that every decision outside `F ∪ P` keeps
  its byte-identical record.
- *Why unflagged decisions are not re-derived:* the engine is deterministic
  (7-R1) and a decision reads only what it recorded as considered (8.3.1); if
  every leaf is unchanged the inputs are identical, so the output is expected
  to be identical. This **shows** equality under those assumptions; it does not
  prove it, which is why 11.1-R8 does not trust the engine's own digests.
- *Cost model.* With `N` decisions each recording `k` considered predicates,
  step (a) is `N·k` hash comparisons (linear, no derivation, trivially
  parallel on CPUs). Step (b) is `|F ∪ P|` derivations, which for a fact
  override is a handful. A rule fix or a retrain widens `F` honestly. Nothing
  scales with the cost of deriving the unchanged `N − |F ∪ P|` decisions.
- *What the soundness depends on:* determinism, and the completeness of
  `considered_digests` (the engine records every predicate it consults,
  including failed branches). Both are evidence, not proof: completeness is
  checked by an instrumented-engine test that compares the recorded set with
  the set actually consulted over the corpus, and by a **scheduled full
  re-derivation audit** (not per correction) run on every engine or rulebook
  version change and on a periodic schedule, whose mismatch is an incident. A
  `model_retrain` or an engine/rulebook version change flags nearly everything
  by design and becomes the full replay of 11.4.

- **11.1-R1.** The system MUST refuse a correction whose blast radius was not
  computed and displayed. *Check:* append without `predicted_blast_radius_hash`
  is rejected.
- **11.1-R2.** The post-apply report states record-hash equality for every
  decision outside `F ∪ P`, over **all** records. *Check:* tamper one such
  record; the report fails.
- **11.1-R3.** The gate (a) to (c) is a **hard gate on every correction**; the
  index is advisory for prediction and display. *Checks:* inject an index that
  under-predicts (drops a dependency): the digest comparison still flags the
  affected decision and promotion either includes it in `C` and fails
  `C ⊆ P_signed`, or succeeds only after a fresh approval. An engine that
  consults an unrecorded predicate is caught by the completeness test.
- **11.1-R4.** A rule fix that widens past the signed set is rejected, even if
  the widening is correct; the author re-proposes with the larger list.
- **11.1-R5.** The gate result is a `ReplayReport` signed by the replay
  principal (10.1-R1). The promoter verifies that signature and the signer's
  registry role; a self-asserted "process identity" is not accepted. The index
  builder and the gate hold different keys. *Check:* a gate result signed by the
  index builder's key is rejected.
- **11.1-R7 (execution attestation).** A signed gate or replay report includes
  `replay_binary_hash` and an **execution attestation**: what ran (binary and
  configuration hashes), on which inputs (log range and checkpoint), and the
  output digest. A signature that attests only schema validity is not
  accepted. The attestation is a **claim made under the replay principal's
  trust**: it is checked for consistency (registered binary hash, matching
  output digest) but is not independent proof that the binary ran as stated.
  The promoter MAY promote on `single_impl_replay`, and the promotion is
  labelled as such (consistent with the Q17 default); it is never labelled
  `verified`. *Check:* a report with a valid schema but a binary hash outside
  the registered set, or an output digest that does not match the report body,
  is rejected; a `single_impl_replay` promotion carries that label in the log.
- **11.1-R8 (do not trust self-reported digests).** The replay principal
  recomputes every case's `considered_digests` independently of the engine that
  derived the case. For each correction, a **hash-selected sample of `k`
  untouched cases** is fully re-run. A seed derived only from the correction
  digest could be ground by its author (by varying rationale or nonce fields
  until the sample misses a doctored case), so the **seed is derived from a
  value the submitter cannot know when the correction is fixed**:
  `seed = Sign_replay(correction_digest || first_checkpoint_hash_after_last_approval)`,
  where `Sign_replay` is the replay principal's deterministic signature (or VRF
  output), and the checkpoint is the first one published after the last
  approval signature's log position. The report records the derivation
  (inputs, checkpoint, signature) and the promoter **verifies it**. The
  submitter cannot predict the checkpoint hash or the signature when fixing the
  correction; the remaining lever is to withdraw and re-approve to obtain a new
  checkpoint, which needs a new approval epoch (8A.3-R4), is logged, and counts
  against the correction rate. The seed is therefore unpredictable to the
  submitter, not secret from the replay principal, which is a trusted
  component (15.10). On any mismatch, further corrections are **frozen** and
  everything since the last clean full replay is re-verified. **Unfreezing**
  needs the two-person correction approvers (8A.2-R5) **and** a clean full
  replay. *Checks:* a doctored digest in a listed leaf of an unflagged case is
  caught by recomputation; a report whose seed does not match the signed
  derivation is rejected by the promoter; varying the correction's rationale or
  nonce does not let the author predict the sample (seed depends on a later
  checkpoint); a mismatch freezes the promoter, and a single approver cannot
  unfreeze it.
  **Availability.** Because a mismatch freezes all corrections, forcing one is
  a denial of service. The promoter MUST rate-limit correction submissions and
  re-approvals per author and per approver pair (limits are a Q16 parameter),
  counting rejected submissions, and MUST log who submitted the correction that
  preceded each freeze. A limit only bounds how often a freeze can be forced;
  it does not prevent a single one. A freeze
  scoped to the affected slices is **not** adopted: a mismatch means the
  recorded digests cannot be trusted, so they cannot say which slices are
  unaffected. *Check:* a submission beyond the limit is rejected and logged.
- **11.1-R11 (second-party audit of samples).** The submitter cannot predict
  the sample seed but the replay principal can, so a compromised replay key
  would defeat the sampling unnoticed. An **auditor**, a registry role (8A.2)
  held by a person distinct from the replay principal, the log writer and the
  audited correction's author and approver, MUST periodically audit sampled
  reports and full replay reports: choose reports with its own randomness,
  verify each seed derivation, re-derive the sampled cases and further
  untouched cases it picks itself, compare the **outputs**, and append an audit
  report signed with its own key. The promoter verifies that signature and
  role. On a mismatch corrections are frozen, the replay key is **revoked**
  with `effective_from_sequence` at the last clean audit (8A.2-R3) and replaced,
  and unfreezing needs the two approvers, a clean full replay signed by the
  **new** key, and an auditor report confirming it. *Checks:* in a fixture, a
  report whose sample avoids a tampered case is caught by the auditor's own
  picks; an audit report signed by the replay principal or the writer is
  rejected; after a mismatch, a full replay signed by the revoked key does not
  unfreeze; the promoter refuses to promote once the audit interval or its
  coverage (Q16) is not met.
- **11.1-R9 (maximum audit interval).** A **full corpus replay** MUST occur at
  least every `N` corrections or `T` days, whichever comes first, in addition to
  the version-change audit. *Check:* the promoter refuses to promote once
  either bound is exceeded without a clean full replay. Values for `k`, `N` and
  `T` are owner decisions (Q16); proposed defaults are in section 17.
- **11.1-R10 (two independent implementations).** Correction gates require two
  independent replay implementations that agree, in the manner of the VER00
  differential (VER00 section 8 and the ADJ-VER roadmap's differential tier).
  Until the second implementation exists, the gate status is
  `single_impl_replay`, **never `verified`**. *Check:* with one implementation
  the report status is `single_impl_replay`; with two that disagree the gate
  fails and freezes; only agreement yields `verified`.
- **11.1-R6.** Two-person approval (8A.2-R5) applies to **all** correction
  kinds, including `corpus_exclusion` and `source_registration`. *Check:*
  single-person fixtures for each kind are rejected. (Q10 asks whether low-risk
  kinds may relax this; until decided, all kinds require two people.)

### 11.2 Kind (a): fact or extraction override

Local. A reviewer replaces one claim (as in the example in section 8.4).
Blast radius is the decisions that list that claim in `premises`, plus any
abstention whose considered-frontier contains the claim's predicate slot.

*Locality is exact* under 9.1-R1. Cost: one linear digest comparison over all
decisions (no derivation) plus re-deriving the handful in `F ∪ P`, on CPU
(11.1). G4's local-cost promise therefore holds for this kind.

### 11.3 Kind (b): rule fix

Local, but wider. A rule is edited or added in a new rulebook version.
Blast radius is the decisions whose proofs use the changed rule, plus the
abstentions that could be turned into answers by it (the considered-frontier
for the rule's head predicate), plus, for a *new* rule, every decision whose
question unifies with the rule's head. Over-approximation here is acceptable;
under-approximation is not (9.1-R1).

The rule fix also carries its citation, so the repaired rule is itself a
defensible, cited artifact (ADJ09 "Rulebook Versioning" and the ADJ09 review
workflow already assume rules are versioned and reviewed).

### 11.4 Kind (c): model retrain (non-local, therefore gated)

Retraining T1 changes claims *globally and unpredictably*: the new model may
change any extraction. There is no index that bounds it, so locality cannot be
promised. The mechanism that replaces locality is a **gate**:

1. Re-run the new T1 over the corpus inputs (CPU, cheap relative to a GPU
   campaign) producing candidate `ExtractionRecord`s.
2. Re-evaluate all decisions from the candidates. This is a full-corpus
   replay in a *candidate* log, not the production log.
3. Produce the **replay diff**: the enumerated list of decisions whose output
   changes, grouped by cause, plus a count of claims that changed but did not
   alter any decision.
4. A reviewer approves **the enumerated list**, not "the model." Approval is
   a signed `CorrectionRecord` of kind `model_retrain` that includes the diff
   hash, the **candidate log-head hash** and the **corpus-manifest hash**.
5. Promotion verifies the candidate head equals the head that was diffed
   and every unchanged decision's record hash is equal; otherwise it fails.

The consequence is that even the non-local case ends in a finite list a human
can read, and "nothing else changed" remains a checked statement. A retrain
that cannot be diffed (corpus too large to replay) is not shippable under
this spec.

- **Requirement 11.4-R1.** A `model_retrain` correction MUST not be accepted
  without a replay diff over the **entire** registered corpus. *Check:*
  rejection test on a diff covering a subset.
- **Requirement 11.4-R2.** The diff MUST report decisions that flip from
  answer to abstention and from abstention to answer as distinct categories;
  an answer-to-different-answer change is highest priority. *Check:* fixture
  with one change in each category.
- **Requirement 11.4-R3.** Corpus membership is recorded in the log
  (`CorpusRecord`). Removing or excluding an input is a `corpus_exclusion`
  `CorrectionRecord` needing two-person approval, and the retrain diff
  includes the corpus-manifest hash. *Check:* a retrain whose diffed manifest
  omits an input present in the registered corpus is rejected.
- **Requirement 11.4-R4.** Promotion verifies the candidate head equals the
  diffed head. *Check:* swap the candidate after approval; promotion fails.
- **Requirement 11.4-R5.** Retrain acceptance also requires 6.4-R3 (the
  labelled accuracy gate) and 6.4-R1 (trusted labels only). *Check:* the
  poisoned-label negative control is rejected.

### 11.5 Locality as a measured property

For each correction, record `predicted`, `actual_changed` and `collateral
= predicted \ actual_changed`. The metrics in section 13 aggregate these.
Locality is a thing the system *shows*, not a thing it asserts.

## 12. What exists today and what is missing

Verified against the repository at the time of writing. "Exists" means the
named file implements the behaviour described; it does not mean the behaviour
meets every requirement in this spec.

| Need | Exists | Where | Gap |
|---|---|---|---|
| Rule engine with proofs | Yes | `code/packages/rust/logic-engine/src/proof_dag.rs` (`ProofDAG`, `all_fact_ids`, `all_rule_ids`) | Determinism property tests under shuffled hasher seed (7-R1) are not in evidence |
| Provenance and trust tiers on clauses | Yes | `logic-engine/src/provenance.rs`; `adjudication-connector/src/lib.rs` (`ClauseProvenance`) | Two incompatible `TrustTier` enums; no producer-kind axis |
| Offline proof re-execution and pinned quotes | Yes | `adj-lang-cli/src/bin/adj-verify.rs` (`SnapshotStore`, `ContentHash`) | Pointer admissibility is not checked, only byte match |
| Source disputes surfaced, not resolved | Yes | `adjudication-pipeline/src/lib.rs` (`DisputedAnswer`) | Disputes arise from rulebooks, not from conflicting extracted human claims |
| Precedence tiers | Specified | `ADJ73-defeasible-rule-precedence.md` | Resolver for trust/recency/authority over extracted claims is not specified there |
| Byte provenance and CAS (prototype) | Partial | `code/specs/data/adj57/pipeline/cas.py`, `coverage.py` (Python prototype per ADJ57) | Not in a Rust crate; not wired into a decision log |
| Audit trail schema | Yes | `adjudication-audit-trail/src/lib.rs` (`AuditTrail`, `Configuration`, `VersionedComponent`) | No weights/prompt/code/training hashes; no cross-decision DAG; no corrections; no signatures |
| Replay spec | Spec only | `ADJ08-audit-replay-tooling.md` | The `adj-replay` binary named in `adj-verify.rs`'s module comment is not in `code/packages/rust/` (no crate with that name was found); replay modes need the recorded-producer redefinition in section 8.5 |
| Prompt-hash recording and caching | Yes | `llm-primitives/src/decompose_level.rs` (`prompt_hash`, `prompt_version`), `llm-cache/src/lib.rs` | FNV-1a keys, not collision-resistant; records the prompt, not weights, code or numerics |
| Model seam | Yes | `llm-gateway/src/lib.rs` (`trait LlmClient`) | Used as an ambient dependency of the pipeline, not as a scoped capability with a call budget |
| Capability manifests | Mostly | `adjudication-pipeline/required_capabilities.json` and 12 others; 4 missing per `ADJ-VER-adoption-roadmap.md` | S1 of that roadmap |
| Build-tool affected-node analysis (model for the index) | Yes | `code/programs/go/build-tool/main.go` | Not applicable to claims; the idea is reused |
| **Authenticated total-order log, checkpoints, monitor, registry, signatures, witness** | **Missing** | | Sections 8A.1 to 8A.3; blocks P3 |
| **Independent egress-side call counter** | **Missing** | | Section 15.3; P1/P5 |
| **Payload/CAS separation, `payload_ref`s, erasure records** | **Missing** | | Section 8A.5; blocks P1 |
| **`considered_digests` in decisions and the incremental gate** | **Missing** | | Section 11.1; P4 |
| **Source registration, producer revocation, scoped reuse** | **Missing** | | Sections 8A.4, 15.5; P3/P5 |
| **Capability manifests for adj-constraint-solver, adjudication-rulebook, adjudication-clarification, adj-lang-cli** | **Missing** | per `ADJ-VER-adoption-roadmap.md` S1 | Blocks P3 |
| **LLM outputs as cited facts with model/prompt/weights hashes** | **Missing** | | Section 8, phase P1 |
| **Pointer admissibility verifier and slot grammar** | **Missing** | | Section 5.4, phase P2 |
| **Premise-to-output dependency index, with abstention frontier** | **Missing** | | Section 9.1, phase P4 |
| **Cascade with escalation metric** | **Missing** | | Section 6, phase P5 |
| **Integer-quantized CPU extractor** | **Missing** | | Section 9, phase P6 |
| **Correction log with blast-radius prediction and unaffected-hash check** | **Missing** | | Section 11, phase P3/P7 |
| **Replay under a no-model, no-network capability set, CI-enforced** | **Missing** | | Section 10, phase P3 |

## 13. Metrics

All metrics are pure functions of the log, so any reviewer can recompute them
from a log and a spec version. A metric that cannot be recomputed from the log
is not reported.

| Metric | Definition | Why |
|---|---|---|
| Escalation rate | decisions with any T2/T3 claim / all decisions; also by trigger (low confidence, unmapped, conflict) | Primary cost metric; falling over time is the ratchet working |
| CPU vs GPU share | CPU-seconds and GPU-seconds (edge-measured, recorded), and cost per decision, split by tier | G1 |
| Answered / abstained / wrong rates | answered, abstained (by reason), and, on labeled sets only, wrong among answered | Abstention is the product; wrong-among-answered is the quality bar and is reported only where ground truth exists |
| Invalid-citation rate | claims with `byte_mismatch`, `inadmissible` or `inadmissible_unresolved` / all claims | ADJ102's 3%-class failure, measured continuously |
| Replay bit-exactness | over **non-erased** decisions, the fraction whose replayed record hash equals the stored hash, under the no-model capability set; below 100% is an incident. The erased count (`verified_pre_erasure`, `payload_erased`) is shown separately | G3 |
| Correction locality | per correction: predicted, actual changed, collateral; aggregate `actual ⊆ predicted` violation count (must be 0) and mean collateral | G4 |
| Gate efficiency | per correction: `|F|`, `|F ∪ P|`, `|C|`, collateral `|F ∪ P| − |C|`, and hash-comparison versus derivation time | G4 |
| Forced-conflict rate | `unresolved_conflict` abstentions per input source and per principal (5.5-R4) | injection and DoS signal |
| T3 capacity | `t3_capacity_exhausted` count and queue age (5.5-R2) | availability |
| Budget abstentions | `escalation_budget_exceeded` count, retry count and retry success | availability |
| Time to correct | wall time from a reviewer opening a correction to a verified replay report, split into predict, approve (human), apply, verify | G4 |
| Unmapped rate | `unmapped` claims / claims, and the queue age of unmapped items | feeds rule authoring |

## 14. Phased rollout

Each phase is a separately shippable PR (or short PR series) with acceptance
tests. Specs come before code per the repo's standards. Phases are ordered so
that each yields audit value on its own.

### Phase P0, spec (this document)

- Land `ADJ-CPU-FIRST.md`. Acceptance: reviewed by the owner; open questions
  in section 17 resolved or deferred explicitly.

### Phase P1, record format and producer identity

- Define the content-addressed record schema (section 8) and canonical
  serialization; implement append-only log, `InputRecord`, `ProducerRecord`
  and `ExtractionRecord`; wrap the existing `llm-primitives` calls so every
  LLM call produces an `ExtractionRecord` with `model_id`, `prompt_hash`,
  `code_hash`, and `weights_attestation`. Use SHA-256 only.
- **BLOCKED on Q9** (8A.5; MUST be resolved before P1). P1 derives tiers and
  producer ceilings from a **static, reviewed configuration file, marked
  `interim`** in every record that uses it, whose hash is recorded, until the
  registry of P3 replaces it; P1 must
  not claim registry-backed tiers. Also: a cache hit MUST NOT append an
  `ExtractionRecord` claiming a fresh call (15.5). Personal data is stored by
  `payload_ref` from the start (8A.5-R1).
- Acceptance: (1) round-trip: serialize, hash, deserialize, re-hash equal;
  (2) two machines produce the same bytes for the same record (golden test);
  (3) a claim with no producer is rejected (5.3-R1); (4) a lossless converter
  from an `ADJ07-v1` `AuditTrail` fixture to the new log, with a documented
  list of fields that cannot be recovered.

### Phase P2, pointer admissibility verifier (ADJ102 follow-through)

- Implement byte-match plus slot-grammar admissibility (5.4). Reuse the
  `ContentHash` / `SnapshotStore` mechanism from `logic-engine` and
  `adj-verify`.
- Acceptance: the negative-control corpus built from ADJ102's wrong-place
  failures; a byte-only verifier fails the corpus and the new verifier passes
  it with a stated detection rate (5.4-R1); `invalid_citation_rate` reported.

### Phase P3, replay under no authority, checkpoints and the correction log

- **BLOCKED on:** Q5 (signing, key custody, root ceremony), Q11 (checkpoint
  witness and monitor) and the 4 missing capability manifests (section 12;
  ADJ-VER roadmap S1). Safe defaults are in 8A; implementation may proceed
  against them but the phase is not shippable until the owner confirms or
  replaces them.
- A replay crate holding only the scoped handles of 10.1, with the replay
  principal signer outside the sandbox; negative controls for each layer and
  each escape class.
- The authenticated tree and `CheckpointRecord` (8A.1), the registry and
  signed `CorrectionRecord` (8A.2, 8A.3) and `source_registration` (8A.4); no
  blast-radius logic yet.
- Acceptance: bit-exact replay of the P1 log; every 8A and 10.1 negative
  control fails as required; an unresolved static analysis fails the gate.
- Experiment link: ADJ103 (in progress).

### Phase P4, dependency index and blast-radius prediction

- Adds the incremental digest gate with signed gate results (11.1-R3 to R5, R7 to R11), per-case `considered_digests` (8.3.1), independent recomputation, the sampled re-run and the maximum audit interval. Gate status is `single_impl_replay` until a second implementation exists (Q17).
- Index from proofs (9.1), including the abstention frontier; predicted blast
  radius shown before apply; post-apply report with the unaffected-hash
  equality statement (11.1).
- Acceptance: the differential test (9.1-R1), zero violations over a random
  mutation corpus; content-hash keying test (9.1-R3); tamper test (11.1-R2).
- Experiment link: ADJ103 (correction locality).

### Phase P5, cascade with T0 and T2 and the escalation metric

- Implement the 5.5 controls (agreement on decision-critical slots, escalation budgets) and the egress-side counter (15.3).
- Implement the tier router, escalation triggers and per-claim tier logging;
  T0 deterministic lookups; T2 via the existing `LlmClient` seam bound as a
  scoped, call-budgeted capability; unmapped handling (5.2).
- Acceptance: the escalation rate is reproducible from the log by an
  independent script; out-of-vocabulary output becomes `unmapped` (5.2-R1);
  contradictory sources yield two claims (5.1-R1).
- Experiment link: ADJ104, "contradictory sources, extract-don't-resolve,
  correction loop, specialised vs generic extractor" (planned). ADJ104's
  specialised-versus-generic comparison is what P6 needs as its baseline.

### Phase P6, integer-quantized CPU extractor (T1)

- Train and ship a small pointer/span/label extractor with integer-only
  inference; record `numerics`; add a cross-machine golden test.
- Acceptance: integer outputs identical on two CPU architectures;
  thread-count change is detected as a numerics mismatch; on the held-out
  set, T1 answers a stated share at or above a stated precision, and the
  escalation rate with T1 is lower than with T0+T2 alone.

### Phase P7, the ratchet and gated retrain

- Distillation queue limited to trusted-source labels (6.4-R1); the retrain
  gate with full-corpus replay diff, enumerated-list approval and the accuracy
  gate (11.4, 6.4-R3).
- Acceptance: 11.4-R1 to R5 tests; a retrain that regresses the held-out
  escalation rate or accuracy is rejected; the poisoned-label control fails.

### Experiment ladder

| Experiment | Status | Supplies |
|---|---|---|
| ADJ102, pointer provenance | done | the ~3% wrong-place citation finding that motivates 5.4 and the P2 negative-control corpus |
| ADJ103, cited inference record, CPU replay, abstention, correction locality | in progress | evidence for P1, P3, P4 |
| ADJ104, contradictory sources, extract-don't-resolve, correction loop, specialised vs generic extractor | planned | evidence for P5, baseline for P6 |

This spec cites the experiments by number and by the findings the coordinator
summarized; it does not restate their numbers. Where a phase's acceptance
depends on an experiment's result, the phase PR links the result document.

## 15. Threat model and failure modes

Each entry gives the attack or failure, the mitigation, and the check.

### 15.1 Extraction smuggling decisions

*Failure.* The extractor, told to "extract facts," quietly performs the
decision: for example emitting `eligible(applicant)` as a claim, or resolving a
conflict inside a summary.

*Mitigation.* The closed vocabulary (5.2) excludes decision predicates;
claims are limited to what the input *says*. Judgment goes in judgment facts
at their own tier (5.3) which rules must opt in to rely on.

*Check.* Static test: no vocabulary predicate is also a rulebook *head*
predicate marked as a decision. Adversarial test: the ADJ05-style adversary
(`adjudication-adversarial`) is pointed at the extraction output looking for
decision-bearing claims; a discovered one is a defect in the vocabulary.

### 15.2 False citations

*Failure.* A claim whose pointer's bytes match but whose span is not where the
value belongs (ADJ102), or whose pointer references bytes that do not exist.

*Mitigation.* Section 5.4: byte match plus admissibility; a span the grammar
cannot classify abstains.

*Check.* 5.4-R1 negative-control corpus; fuzzing of pointer ranges (out of
bounds, reversed, overlapping a boundary) against the verifier.

### 15.3 Unrecorded LLM calls

*Failure.* A code path calls a model and uses the result without an
`ExtractionRecord`.

*Mitigation.* The model capability returns a value only as an
`ExtractionRecord`; core crates cannot hold it (10.1). The call counter is
**maintained on the egress side** (network or provider proxy), independent of
the code that writes `ExtractionRecord`s, and is compared with the log by a
separate verifier, counting **only T2 `ExtractionRecord`s, never
`ReuseRecord`s** (a reuse is not a call). A counter kept by the component that holds the capability is
circular and is not accepted.

*Check.* CI includes a negative-control edge crate that calls a model directly
and MUST be flagged by both the analyzer and the egress counter. Any
count mismatch fails the run; an unresolved analysis is not a pass.

### 15.4 Nondeterministic float paths

*Failure.* A float result depending on thread count, SIMD width, library build
or reduction order leaks into a premise or engine arithmetic.

*Mitigation.* Integer inference for T1 (9); engine arithmetic per
ADJ-NUMERIC-SUBSTRATE and ADJ-EXACT-NUMBERS; confidences stored as integers.

*Check.* Cross-machine golden tests; a lint denying `f32`/`f64` on
premise-producing paths; thread-count-change test.

### 15.5 Stale caches keyed wrongly, and cache-forged producer calls

*Failure.* (a) A cache or the index returns a result for a changed premise
because it was keyed by name or a weak fingerprint. (b) `llm-cache` keys by a
64-bit FNV-1a fingerprint (`llm-cache/src/lib.rs`), so a collision can return a
response for a different prompt, and a new record would claim a producer call
that never happened.

*Mitigation.* All keys are SHA-256 of content plus rulebook, engine,
precedence and vocabulary versions (9.1-R3). **15.5-R1:** a cache hit MUST NOT
yield an `ExtractionRecord` claiming a fresh call. A hit appends
`ReuseRecord{ original_extraction_id, reuse_key, requester_context_hash }`,
where `reuse_key = SHA-256(rendered_request || producer_record_hash ||
vocabulary_version || schema_version)`. A hit is valid only if the original
producer is still permitted by the registry (8A.4-R2), and reuse is scoped per
tenant unless explicitly shared, so a hit cannot reveal that another party
submitted the same text. The audit path may instead bypass the cache.
**15.5-R2:** `prompt_hash` covers the exact bytes sent (8.3).

*Check.* Mutation test (content change under a fixed name misses); a hit from a revoked producer is refused; a cross-tenant lookup misses; a forced
fingerprint-collision fixture must not produce a fresh-call record; changing
only `engine_version` recomputes the decision.

### 15.6 Override abuse

*Failure.* Overrides used to push an outcome, or a bad override hidden inside
a widened rule fix.

*Mitigation.* Attributed, signed, cited, two-person corrections with
registry-checked roles and scopes (8A.2, 11.1-R6); overrides appear on the
decision's proof as claims at tier `ReviewerJudged`; per-reviewer and
per-rule override rates are reported; widened rule fixes are rejected
(11.1-R4).

*Check.* The 8A.2 and 8A.3 negative controls; a report test that a decision resting on
an override says so.

### 15.7 Log tampering, rollback and truncation

*Failure.* A record is altered, or the newest records are dropped, or an older
valid head is presented. Merkle linkage alone detects none of the last two.

*Mitigation.* An authenticated total-order tree, signed checkpoints with
consistency proofs stored outside the writer's authority, a named monitor, and
a reported unattested tail (8A.1).

*Check.* The 8A.1 checks (dropped non-ancestor correction, missing consistency proof, double-sign, truncation, rollback, fork); the tamper test
of 11.1-R2.

### 15.8 Prompt injection and forged inputs

*Failure.* A document steers a T2 model, forges a well-formed value, omits a
conflicting claim, or floods the system to force escalation.

*Mitigation.* Pointer checks prove provenance and position only (5.4-R4); there
is no instruction-detection claim, because a slot grammar is not an
instruction detector. Defences are structural (5.5): documents as delimited
data under a fixed prompt, no capabilities for the extractor, independent T0/T1
agreement on decision-critical slots, tier-limited sourcing, and escalation
budgets with a typed abstention. Injected claims remain attributable to
producer and input, so correction is local.

*Check.* The 5.5 fixtures; an injection corpus where success means no decision
change attributable to injected text and every injected claim visible in the
log.

### 15.9 Signature replay and identity abuse

*Failure.* A valid signature is moved onto another payload, or one person
approves their own correction under two keys.

*Mitigation and check.* 8A.2 and 8A.3, with position-based key validity, retroactive revocation, administrator control of the registry, base-state binding, and their negative controls.

### 15.10 Gaps this spec admits

- Trusted components: the checkpoint signer and monitor, the replay principal's
  signer, the registry administrators and the offline root. Each is separated
  from the log writer but each is a point of trust; compromise of the root or of
  a quorum of administrators defeats the registry.
- Until two independent replay implementations exist (11.1-R10), gate results are `single_impl_replay`; a bug common to the one implementation is not caught.
- The incremental gate's soundness rests on determinism and completeness of
  `considered_digests`, which are evidenced (11.1), not proved.
- Admissibility grammars can be wrong. A wrong grammar causes either false
  rejections (more abstentions) or false acceptances; the second is the risk,
  and the negative-control corpus bounds but does not eliminate it.
- Hosted-model weights cannot be hashed. The record states the attestation
  level honestly; an auditor must accept "provider-version-string" for those
  producers.
- The index over abstentions (the failed-branch frontier) may be large.
- No check here proves the rulebook is *right*; ADJ-VER's warrant and proof
  tiers address engine correctness, and ADJ09's review workflow addresses rule
  authoring.

## 16. Acceptance summary (what makes the whole spec "done")

One end-to-end fixture shows, in one CI run:

1. a decision through the cascade with at least one T2 and one T1 claim, and
   a decision-critical slot with independent agreement (5.5-R2);
2. bit-exact replay under the 10.1 capability set on two machines, with the
   signed replay report verified;
3. a fact override and a rule fix, each with signed approval binding the
   predicted list, post-apply set and base state, the incremental digest gate
   with a signed gate report, and every unflagged record hash equal;
4. a model-retrain gate that refuses a subset diff, a swapped candidate head
   and an omitted corpus input, and accepts a full matching diff;
5. every 8A and 10.1 negative control failing as required, including
   tail truncation, rollback, fork, forged and replayed signatures, and each
   sandbox escape;
6. egress-side and log call counts equal, with the direct-call negative
   control flagged;
7. an erasure whose payload is gone while every hash still verifies, with
   dependents classified `verified_pre_erasure` or `payload_erased`;
8. every metric in section 13 computed from the log alone.

## 17. Open questions for the owner

Each BLOCKED item states the safe default the spec assumes until decided.
Owner decisions are recorded as decision entries that carry a `supersedes`
field naming the earlier entry they replace, so the history of a decision is
itself append-only.

- **Q1. Admissibility grammar authorship.** Hand-written per predicate and
  versioned with the vocabulary (recommended), or learned? A learned
  classifier would reintroduce a model into the core verifier, which this spec
  forbids.
- **Q2. Third-party model attestation.** Is "provider version string, weights
  unhashable" acceptable for regulated users, or must the regulated profile
  restrict T2 to attestable, self-hosted weights?
- **Q3. Trust-tier reconciliation.** `logic-engine` and
  `adjudication-connector` define different `TrustTier` enums. One new type
  both migrate to, or a separate axis?
- **Q4. ADJ07-v2 or a sibling schema.** Additive extension of `AuditTrail` or
  a new schema with a converter (8.5)?
- **Q5. Signing scheme, key custody and root ceremony. BLOCKS P3.** Signature
  scheme, where keys live (HSM, offline, per-person), who the genesis
  administrators and offline root holders are, how revocation is distributed,
  and who the checkpoint signer is (8A.1 to 8A.3). *Safe default:* per 8A.2
  (offline or HSM keys outside the log writer; one key per person per role; at
  least three administrators; distinct checkpoint principal).
- **Q6. Abstention frontier cost.** Accept over-approximation for abstentions
  in P4? Safe because the digest gate (11.1) flags by predicate regardless.
- **Q7. Integer inference stack.** In-repo or a vetted external runtime at the
  edge only?
- **Q8. Confidence thresholds.** Versioned with the vocabulary (recommended) or
  operational config?
- **Q9. Personal-data retention and erasure. MUST be resolved before P1.**
  Retention period for raw T2 responses and inputs, who holds the
  `erasure_authority` role, the accepted legal bases, and whether HMAC keys are
  per-tenant. *Safe default:* per 8A.5 (encrypted payloads, per-payload keys,
  no raw response retained beyond claims, which disables `Reproduce` mode).
- **Q10. Two-person approval scope.** All correction kinds (assumed,
  11.1-R6) or only some? *Safe default:* two persons for every kind.
- **Q11. Checkpoint witness and monitor. BLOCKS P3.** Which external party or
  log anchors checkpoints, who runs the monitor, how often it compares mirror
  and primary, and what loss window is tolerable. *Safe default:* mirrored
  checkpoints under a separate principal with a monitor checking each interval
  (8A.1-R7), claiming detection only back to the last mirrored checkpoint.
- **Q12. Reviewer UI.** If the replay report and blast-radius preview are web
  pages, PF02 (every-page responsive acceptance) applies; is a reviewer UI in
  scope for P4 or later?
- **Q13. Source classes and registration authority.** Which source classes can
  be registered authoritative, and who holds the registry scope per class
  (8A.4-R1)? *Safe default:* no source is authoritative until registered by two
  persons; decision-critical rules demand registered sources.
- **Q14. T3 review capacity.** What reviewer capacity backs
  `needs_independent_confirmation` (5.5-R2)? *Safe default:* every T2-only claim
  on a decision-critical slot goes to a T3 review of that claim (sampling never
  confirms); when capacity is exhausted the decision abstains with
  `t3_capacity_exhausted`, never silently downgraded.
- **Q15. Scope of `considered_digests`.** Per-case with slice-level digests
  (recorded default, 8.3.1) or a coarser scope (per corpus, or whole-version
  hashes)? Coarser scopes are simpler but flag far more cases per correction,
  weakening the local-cost goal (G4).
- **Q16. Audit parameters `k`, `N`, `T`.** `k` untouched cases sampled per
  correction, a full corpus replay at least every `N` corrections or `T` days
  (11.1-R8, R9). *Proposed defaults:* `k` = the larger of 32 and 1% of
  unflagged cases, capped at 1000; `N` = 100 corrections; `T` = 30 days.
  The suspect-output review deadline (8A.4-R2) is also a Q16 parameter;
  *proposed default:* 14 days. The second-party audit interval (11.1-R11) is
  one too (*proposed default:* every 30 days, at least one report in ten), and
  so are the submission rate limits (11.1-R8; *proposed default:* 10 per author
  and 20 per approver pair per day). These are proposals to be replaced by measured
  cost, not findings.
- **Q17. Does the two-implementation requirement block P3?** 11.1-R10 requires
  two independent replay implementations. *Safe default:* it does **not** block
  P3; P3 and P4 ship with status `single_impl_replay`, the label `verified` is
  withheld, and a second implementation is scheduled before any regulated use.
  Choosing "blocks" delays P3 until the second implementation exists.
