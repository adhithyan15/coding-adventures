# ADJ-CPU-FIRST — Nondeterminism at the Edges, Recorded; Determinism in the Core, Recomputed

> **Status (2026-12-15): design proposal.** Nothing in this document is
> implemented as a whole. Section 12 maps each requirement to what exists in
> the repo today and what is missing. Section 14 splits the work into
> separately shippable phases. Experiments ADJ102 (done), ADJ103 (in
> progress) and ADJ104 (planned) are the evidence ladder; their result
> documents are not part of this spec and are cited by number only.
>
> **Revision 2** folds in a security review (rollback and truncation,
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
  bit-for-bit, on a machine with no model and no network authority.
- **G4, locally correctable.** A correction is a log entry. Before it is
  applied, the system shows exactly which outputs it will change. After it is
  applied, the system proves every other output is byte-identical.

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
  the `ProducerRecord` kind and a registry policy (section 8.7). A claim whose
  declared tier exceeds what its producer kind may hold is rejected. *Check:*
  negative control: a `large_llm` claim declaring `Authoritative` is
  rejected at append and at replay.
- **Requirement 5.3-R4.** `Authoritative` is assignable only to claims whose
  pointers all resolve into inputs registered as authoritative sources, never
  to model output or human judgment. *Check:* negative control: an
  `Authoritative` claim pointing into an unregistered input is rejected.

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
  requirement.

### 5.5 Untrusted inputs, omission and escalation abuse

The verifier sees only claims that are present, so it cannot detect an
omitted conflicting claim or an over-claim. Attacker-controlled input can also
steer the weaker path or force costly escalation.

- **Requirement 5.5-R1.** The model channel presents documents as delimited
  data under a fixed system prompt, and the extractor holds no capability
  other than emitting claims (no tools, no fetch). *Check:* the prompt
  template is hashed into `prompt_hash`; a static test confirms the extractor
  is constructed with no capabilities; an injection fixture cannot cause a
  fetch.
- **Requirement 5.5-R2.** For each **decision-critical slot** (declared in
  the vocabulary), an independent T0 or T1 extraction MUST agree with the
  claim used; disagreement or absence yields the typed abstention
  `unresolved_conflict`. This bounds omission and over-claiming. *Check:*
  fixtures with an omitted claim and an over-claim each yield
  `unresolved_conflict`, not an answer.
- **Requirement 5.5-R3.** Claims sourced only from lower-provenance documents
  (for example user-uploaded material) are tiered accordingly, and high-stakes
  rules MUST demand a minimum tier from trusted sources (5.3-R2). *Check:*
  engine test: a verdict resting only on an uploaded-document claim abstains
  with `premise_below_required_tier`.
- **Requirement 5.5-R4.** Escalation is rate-limited per submitter and per
  decision. An exhausted budget yields the typed abstention
  `escalation_budget_exceeded`, never a silent downgrade to a weaker path.
  *Check:* a flood fixture exhausts the budget; the next decision abstains
  with that reason and the log records the budget state.

## 6. The cascade

### 6.1 Tiers

| Tier | Producer | Output shape | Cost class | Deterministic? |
|---|---|---|---|---|
| T0 | Deterministic lookup / retrieval (exact match, regex anchored to the slot grammar, table lookup, CAS retrieval) | Claim with pointers | CPU, microseconds | Yes, by construction |
| T1 | Small CPU extractor: encoder-only or constrained decoding, emitting pointers, spans and labels from the closed vocabulary; integer-quantized | Claim with pointers, plus a confidence | CPU, milliseconds | Yes, with integer inference (section 9) |
| T2 | Large LLM | Claim with pointers, judgment facts | GPU, seconds, expensive | No; made deterministic by recording |
| T3 | Human reviewer | Claim or judgment fact, signed | Human time | No; made deterministic by recording |

A tier answers or escalates. It escalates on exactly three triggers:

1. **Low confidence**, below a per-slot threshold stored in the cascade
   config.
2. **Unmapped concept**: the content does not fit the vocabulary.
3. **Conflict**: the tier's output disagrees with another claim in a way the
   precedence rules cannot resolve (for instance a T1 claim contradicting a
   higher-trust recorded claim).

Confidence is advisory: it MAY cause escalation (trigger 1) but MUST NOT
suppress triggers 2 or 3 (**Requirement 6.1-R1**; *check:* a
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

Each escalated T2/T3 output, once verified, is a labeled example (input span,
vocabulary label, producer). A distillation job periodically trains the next
T1 on this queue and on corrected records. The ratchet has three properties:

- It is **gated**: a new T1 is a model retrain, correction kind (c) in section
  11, and ships only after the full-corpus replay diff is reviewed.
- It is **measured**: the escalation rate on a held-out set of previously
  escalated inputs falls, or the retrain is rejected.
- It is **recorded**: the new T1's training-run manifest hash is part of every
  future claim it produces.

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
| `escalation_budget_exceeded` | escalation was needed but the per-submitter or per-decision budget is exhausted (5.5-R4) |
| `payload_erased` | a needed payload was crypto-erased (section 8.8); replay degrades to this, never to a guess |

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
  `adj:<record-kind>:v<schema>\0` followed by the canonical form **with the
  `id` field omitted** (including `id` in its own hash is circular). *Check:*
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
ReuseRecord        -- a cache hit: points at the original ExtractionRecord (15.5)
CheckpointRecord   -- signed, sequenced anchor of the log head (8.6)
RegistryRecord     -- key, person, role, scope and revocation entries (8.7)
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
| `reviewer_id` | for `human`, a stable id; credentials live outside the log |

For hosted third-party models the weights are not hashable. The record states
that explicitly (`weights_hash: null, weights_attestation: "provider-version-string"`)
rather than inventing a hash. A producer MUST NOT self-declare its attestation
level: the level is assigned by the producer registry (8.7) from how the
producer was onboarded, and a record whose declared level exceeds the
registry's is rejected (**8.3-R1**; *check:* negative control). This is the honest form of "determinism by
recording, not re-execution."

**ExtractionRecord**

| Field | Meaning |
|---|---|
| `id` | per 8.1-R2 |
| `inputs` | list of `input_hash` (the bytes the producer saw) |
| `producer` | `ProducerRecord` hash |
| `tier` | `T0`, `T1`, `T2`, `T3` |
| `escalated_from` | previous `ExtractionRecord` hash, and the trigger, if any |
| `raw_output_hash` | SHA-256 of the producer's raw response, kept in the CAS for audit |
| `claims` | list of claims, below |
| `vocabulary_version` | hash of the predicate vocabulary used |
| `recorded_at` | timestamp from an injected clock, informational only; never a premise |

**Claim**

| Field | Meaning |
|---|---|
| `predicate` | from the vocabulary, or `unmapped` |
| `args` | values; each copied value has a pointer |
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
| `supersedes` | previous `DecisionRecord` hash, if this is a re-derivation after a correction |

**CorrectionRecord**

| Field | Meaning |
|---|---|
| `kind` | `fact_override`, `rule_fix`, `model_retrain`, `corpus_exclusion` |
| `target` | claim hash / rule id / producer id / input hash |
| `new_value` | replacement claim, rule version, or producer record |
| `citation` | pointers or reviewer rationale (a correction without one is rejected) |
| `predicted_blast_radius_hash` | SHA-256 of the sorted predicted decision-id list |
| `post_apply_set_hash` | SHA-256 of the exact post-apply record set |
| `candidate_head_hash` | `model_retrain` only: head of the diffed candidate log |
| `corpus_manifest_hash` | `model_retrain` only: manifest the diff covered |
| `author_sig`, `approver_sig` | signatures per 8.7 over the record id (signatures excluded) |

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
regression test* but is never an audit replay and requires different
capabilities (section 10). ADJ08's treatment of `User` and `Expert` dialogue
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

### 8.6 Checkpoints: anchoring the log head against rollback

A Merkle DAG protects only records that other records depend on. Dropping the
newest records (a `CorrectionRecord`, say) or presenting an older head leaves
a consistent log with a different verdict, so the head itself must be
anchored.

- **8.6-R1.** The head MUST be anchored by a `CheckpointRecord` carrying
  `sequence`, `prev_checkpoint_hash`, `head_hash` and `signer_key_id`,
  signed.
- **8.6-R2.** Checkpoints MUST be written to storage outside the log writer's
  authority: a separate principal, or an external transparency log or witness.
- **8.6-R3.** Verification MUST fail if the presented head is not a
  descendant of the latest known checkpoint, or if `sequence` regresses.
- **8.6-R4.** Records after the last checkpoint are explicitly **unattested**;
  the checkpoint interval bounds the undetected-loss window, and reports MUST
  state the count of unattested records.
- *Checks (all MUST fail verification):* a tail-truncation test, a
  rollback-to-an-older-valid-checkpoint test, and a fork test (two heads at
  one sequence).

**BLOCKED** on Q5 (signing and key custody) and Q11 (witness). Safe default
until decided: single-writer checkpoints signed by a key held by a principal
different from the log writer, and mirrored to a second storage location under
a third principal; the spec claims only detection of truncation older than
the last mirrored checkpoint.

### 8.7 Identities, signatures and the registry

Author and approver are not bare id strings.

- **8.7-R1.** A `CorrectionRecord` is valid only if: (1) the author and
  approver signatures verify over the SHA-256 of the canonical record
  (signatures excluded), thereby covering `new_value`, `citation`, `target`,
  `predicted_blast_radius_hash` and `post_apply_set_hash`; (2) each signing key
  resolves through a registry (an append-only signed log of `RegistryRecord`s)
  to a distinct **person**, and the key was not revoked at signing time; (3)
  the registry grants that identity the role (author or approver) for the
  correction's kind and target scope; (4) author and approver are different
  persons, not merely different ids.
- **8.7-R2.** Replay MUST verify all of 8.7-R1. A failing correction is
  treated as absent, and the report lists it as `rejected_correction` with the
  reason.
- *Negative controls (each MUST be rejected):* a forged signature; a signature
  replayed onto an altered payload; one person holding two keys; a revoked
  key; the wrong role; an unauthorized scope.
- **8.7-R3.** The registry also maps producers to the tier ceiling and
  attestation level they may hold (5.3-R3, 8.3-R1).
- **8.7-R4.** Signature replay across records is prevented because the signed
  payload includes the domain-separated record id (8.1-R2). *Check:* a
  signature copied to a different correction fails.

**BLOCKED** on Q5. Safe default: Ed25519 (or the repo's available signature
primitive), keys held in an offline or HSM-backed store outside the log
writer, one key per person per role.

### 8.8 Payload storage and erasure

- **8.8-R1.** Payload bytes (InputRecord contents, raw producer outputs) live
  in the CAS **separately** from the Merkle DAG, referenced by hash, so a
  payload can be crypto-erased by destroying its key while record hashes stay
  verifiable.
- **8.8-R2.** After erasure, a replay that needs the payload yields the typed
  abstention `payload_erased`, never a fabricated value. *Check:* erase a
  payload; replay still verifies every hash and reports `payload_erased` for
  dependent decisions.
- **8.8-R3.** Low-entropy sensitive inputs use a keyed hash (HMAC) so the
  public hash cannot be used for guess-and-check linkage.

**BLOCKED** on Q9 (retention policy), which MUST be resolved before P1. Safe
default: all payloads encrypted at rest with per-payload keys; no raw T2
response stored beyond the claims unless a retention rule says so.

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
  independent full-replay gate in 11.1-R3, which does not trust the index.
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

> **Replay holds exactly `{read:log-segment(range), read:CAS(by hash)}`,
> as attenuated, sealed handles (VER00 section 8.6.4), and no clock,
> randomness, process, dynamic-loading, environment, network or model
> capability of any kind.**

The read grants are scoped (CLAUDE.md rule 18): a replay is handed the log
range and the exact content hashes it needs, not the store. Timestamps in the
log are data, not a clock. Because each layer can be defeated individually
(rule 19), three independent layers apply, each with a negative control that
attempts the escape and MUST be flagged:

1. **Interface and manifest.** The replay entry point accepts only the two
   handles; its `required_capabilities.json` lists only them. A signature
   convention alone is insufficient (transitive dependencies, globals, FFI or
   environment variables bypass it), so this layer is backed by layer 2.
   *Control:* a crate that adds a client parameter fails manifest consistency.
2. **Static analysis** (`ca-capability-analyzer`). Flags edges to HTTP
   clients, `LlmClient` implementors, clock and randomness sources, **and**
   process spawning, dynamic loading (`dlopen`), raw syscalls and FFI.
   *Control:* one negative-control crate per class above; each must be
   flagged. An unresolved analysis is **not** a pass (rule 19); this applies
   to the 15.3 and P3 gates.
3. **Observed sandbox** (`capability-os-sandbox`). All sockets denied
   (AF_UNIX included), no shared memory, no inherited file descriptors or
   credentials, under a seccomp allowlist. *Control:* a build that attempts a
   TCP connect, a Unix-socket connect, an inherited-fd read and an
   `execve` must each fail the job visibly.

- **10.1-R1.** The `ReplayReport` is signed by a replay principal distinct from
  the log writer and from every edge principal. *Check:* a report signed by the
  writer's key is rejected.
- **10.1-R2.** Replay's inputs are verified against the checkpoint (8.6)
  before use. *Check:* the 8.6 negative controls run through the replay entry
  point.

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

1. **Predict.** From the index (9.1), compute the blast radius.
2. **Show.** Present the enumerated list with each decision's current and
   projected output, before applying anything.
3. **Approve.** The approver's signature covers the hash of the predicted
   list **and** the hash of the exact post-apply record set (8.7-R1).
4. **Apply atomically** in a candidate log: append the `CorrectionRecord`,
   recompute, append new `DecisionRecord`s.
5. **Verify independently.** An **independent full replay**, in a different
   process from the index builder, computes the actual changed set.
   Promotion fails unless the actual changed set is a subset of the signed
   list and every other record hash is byte-equal.

- **11.1-R1.** The system MUST refuse a correction whose blast radius was not
  computed and displayed. *Check:* append without `predicted_blast_radius_hash`
  is rejected.
- **11.1-R2.** The post-apply report states unaffected-hash equality over
  **all** records. *Check:* tamper one unaffected record; the report fails.
- **11.1-R3.** The full-replay equality check is a **hard gate on every
  correction**, not a report. The index is advisory for prediction and display
  only. *Check:* inject an index that under-predicts (drops a dependency); the
  gate rejects promotion.
- **11.1-R4.** A rule fix that widens past the signed set is rejected, even if
  the widening is correct; the author re-proposes with the larger list.
  *Check:* a rule fix whose true effect exceeds its prediction is blocked.
- **11.1-R5.** The index builder and the verifying replay MUST run as different
  processes with different capability sets. *Check:* process-identity assertion
  in the report.
- **11.1-R6.** Two-person approval (8.7-R1 (4)) applies to **all** correction
  kinds, including `corpus_exclusion`. *Check:* single-person fixtures for
  each kind are rejected. (Q10 asks whether low-risk kinds may relax this;
  until decided, all kinds require two people.)

### 11.2 Kind (a): fact or extraction override

Local. A reviewer replaces one claim (as in the example in section 8.4).
Blast radius is the decisions that list that claim in `premises`, plus any
abstention whose considered-frontier contains the claim's predicate slot.

*Locality is exact* under 9.1-R1. Cost is recomputing a handful of decisions
on CPU.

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
| **Checkpoints, registry, signatures, witness** | **Missing** | | Sections 8.6, 8.7; blocks P3 |
| **Independent egress-side call counter** | **Missing** | | Section 15.3; P1/P5 |
| **Payload/CAS separation with crypto-erasure** | **Missing** | | Section 8.8; blocks P1 |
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
| Replay bit-exactness | fraction of decisions whose replayed record hash equals the stored hash, under the no-model capability set; any value below 100% is an incident | G3 |
| Correction locality | per correction: predicted, actual changed, collateral; aggregate `actual ⊆ predicted` violation count (must be 0) and mean collateral | G4 |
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
- **Prerequisite: Q9 resolved** (8.8; BLOCKED until then). Also: a cache hit
  MUST NOT append an `ExtractionRecord` claiming a fresh call (15.5).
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

- **BLOCKED on:** Q5 (signing and key custody), Q11 (checkpoint witness) and
  the 4 missing capability manifests (section 12; ADJ-VER roadmap S1). Safe
  defaults are in 8.6 and 8.7; implementation may proceed against them but the
  phase is not shippable until the owner confirms or replaces them.
- A replay crate holding only the scoped read handles of 10.1; CI runs the
  corpus under the sandbox; negative controls for each layer and each escape
  class.
- `CheckpointRecord`, registry, signed `CorrectionRecord` with all 8.7
  rejections; no blast-radius logic yet.
- Acceptance: bit-exact replay of the P1 log; every 10.1 and 8.7 negative
  control fails as required; tail-truncation, rollback and fork tests fail
  verification (8.6); an unresolved static analysis fails the gate.
- Experiment link: ADJ103 (in progress).

### Phase P4, dependency index and blast-radius prediction

- Adds the independent full-replay promotion gate (11.1-R3 to R5).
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

- Distillation queue from verified T2/T3 outputs; the retrain gate with
  full-corpus replay diff and enumerated-list approval (11.4).
- Acceptance: 11.4-R1 and 11.4-R2 tests; a retrain that regresses the
  held-out escalation rate is rejected.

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
separate verifier. A counter kept by the component that holds the capability is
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
yield an `ExtractionRecord` claiming a fresh call. Either key the cache by the
full SHA-256 of the rendered request and have a hit append a `ReuseRecord`
pointing at the original `ExtractionRecord`, or bypass the cache on the audit
path. **15.5-R2:** `prompt_hash` covers the exact bytes sent (8.3).

*Check.* Mutation test (content change under a fixed name misses); a forced
fingerprint-collision fixture must not produce a fresh-call record; changing
only `engine_version` recomputes the decision.

### 15.6 Override abuse

*Failure.* Overrides used to push an outcome, or a bad override hidden inside
a widened rule fix.

*Mitigation.* Attributed, signed, cited, two-person corrections with
registry-checked roles and scopes (8.7, 11.1-R6); overrides appear on the
decision's proof as claims at tier `ReviewerJudged`; per-reviewer and
per-rule override rates are reported; widened rule fixes are rejected
(11.1-R4).

*Check.* The 8.7 negative controls; a report test that a decision resting on
an override says so.

### 15.7 Log tampering, rollback and truncation

*Failure.* A record is altered, or the newest records are dropped, or an older
valid head is presented. Merkle linkage alone detects none of the last two.

*Mitigation.* Signed, monotonically sequenced checkpoints stored outside the
writer's authority (8.6); verification fails on a non-descendant head or a
regressing sequence; the unattested tail is reported.

*Check.* The tail-truncation, rollback and fork tests of 8.6; the tamper test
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

*Mitigation and check.* 8.7-R1 to R4 and their six negative controls.

### 15.10 Gaps this spec admits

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
   predicted list and post-apply set, an independent full-replay gate, and
   every unaffected record hash equal;
4. a model-retrain gate that refuses a subset diff, a swapped candidate head
   and an omitted corpus input, and accepts a full matching diff;
5. every 8.6, 8.7 and 10.1 negative control failing as required, including
   tail truncation, rollback, fork, forged and replayed signatures, and each
   sandbox escape;
6. egress-side and log call counts equal, with the direct-call negative
   control flagged;
7. a `payload_erased` replay that still verifies all hashes;
8. every metric in section 13 computed from the log alone.

## 17. Open questions for the owner

Each BLOCKED item states the safe default the spec assumes until decided.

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
- **Q5. Signing scheme and key custody. BLOCKS P3 (and 8.6, 8.7).** Which
  signature scheme, where keys live (HSM, offline, per-person), how revocation
  is distributed, and who is the checkpoint signer. *Safe default:* per 8.6
  and 8.7 (offline or HSM keys outside the log writer; one key per person per
  role; distinct checkpoint principal).
- **Q6. Abstention frontier cost.** Accept over-approximation for
  abstentions in P4? Safe because 11.1-R3 gates on full replay regardless.
- **Q7. Integer inference stack.** In-repo or a vetted external runtime at the
  edge only?
- **Q8. Confidence thresholds.** Versioned with the vocabulary
  (recommended) or operational config?
- **Q9. Personal-data retention and erasure policy. MUST be resolved before
  P1.** Retention period for raw T2 responses and inputs, who may order
  erasure, and whether HMAC keys are per-tenant. *Safe default:* per 8.8
  (encrypted payloads with per-payload keys; raw responses not retained beyond
  claims).
- **Q10. Two-person approval scope.** All correction kinds (assumed, 11.1-R6)
  or only some (for example a single-person fact override with post-hoc
  review)? *Safe default:* two persons for every kind.
- **Q11. External witness or transparency log for checkpoints. BLOCKS P3.**
  Which external party or log anchors checkpoints, and what loss window
  (checkpoint interval) is tolerable? *Safe default:* mirrored checkpoints
  under a separate principal (8.6), claiming detection only back to the last
  mirrored checkpoint.
- **Q12. Reviewer UI.** If the replay report and blast-radius preview are web
  pages, PF02 (every-page responsive acceptance) applies; is a reviewer UI in
  scope for P4 or later?
