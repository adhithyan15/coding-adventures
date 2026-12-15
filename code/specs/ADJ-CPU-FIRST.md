# ADJ-CPU-FIRST — Nondeterminism at the Edges, Recorded; Determinism in the Core, Recomputed

> **Status (2026-12-15): design proposal.** Nothing in this document is
> implemented as a whole. Section 12 maps each requirement to what exists in
> the repo today and what is missing. Section 14 splits the work into
> separately shippable phases. Experiments ADJ102 (done), ADJ103 (in
> progress) and ADJ104 (planned) are the evidence ladder; their result
> documents are not part of this spec and are cited by number only.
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
| `unresolved_conflict` | conflicting claims, no precedence rule applies (a `disputed` answer) |
| `invalid_citation` | the pointer verifier rejected a premise |

Typed abstention is what makes "abstention is far better than hallucination"
operational: an abstention is a normal, countable, auditable output with a
reason, and the reason feeds the unmapped/rule-authoring queue.

- **Requirement 7-R1.** The engine MUST have fixed evaluation order: clause
  order is the order in the rulebook version, with no iteration over a
  hash-ordered collection affecting results, answer ordering, or proof-tree
  shape. *Check:* the same program evaluated 1000 times with a shuffled
  hasher seed and shuffled input-claim order yields byte-identical Decision
  Records (a property test; see ADJ-VER-adoption-roadmap S3 for the property
  lane).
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

### 8.2 Record kinds

```text
InputRecord        -- bytes of a source, interned once (the CAS of ADJ57 L0)
ProducerRecord     -- a registered producer identity (model, reviewer, fetcher)
ExtractionRecord   -- one producer call: inputs, output claims with pointers
DecisionRecord     -- one deterministic evaluation: premises, engine, proof, output
CorrectionRecord   -- a signed override, rule fix, or model-retrain approval
ReplayReport       -- a verification result, including its own hash comparison
```

### 8.3 Fields

**ProducerRecord**

| Field | Meaning |
|---|---|
| `kind` | `large_llm`, `small_model`, `human`, `fetch`, `deterministic` |
| `model_id` | vendor-visible model name (LLM, small model) |
| `weights_hash` | SHA-256 of the weights (in-house) or the provider's version string, stated as unverifiable when only a string is available |
| `prompt_hash` | SHA-256 of the full prompt template plus few-shot, after rendering variable slots out |
| `code_hash` | SHA-256 of the extractor wrapper code (the thing that turns a model response into claims) |
| `training_manifest_hash` | SHA-256 of the training-run manifest, in-house models only (data hashes, seeds, optimizer config, code hash) |
| `numerics` | precision, quantization scheme, thread count, runtime and library versions (section 9) |
| `reviewer_id` | for `human`, a stable id; credentials live outside the log |

For hosted third-party models the weights are not hashable. The record states
that explicitly (`weights_hash: null, weights_attestation: "provider-version-string"`)
rather than inventing a hash. This is the honest form of "determinism by
recording, not re-execution."

**ExtractionRecord**

| Field | Meaning |
|---|---|
| `id` | SHA-256 of this record |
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
| `trust_tier` | per section 5.3 |
| `confidence` | integer in a fixed scale (basis points), set by the producer; used for escalation only, never as an engine premise |
| `verdict_of_verifier` | `ok`, `byte_mismatch`, `inadmissible`, `inadmissible_unresolved` |

**DecisionRecord**

| Field | Meaning |
|---|---|
| `id` | SHA-256 of this record |
| `question` | the query term |
| `premises` | the exact set of claim ids consumed (this is the dependency index source) |
| `rulebook_version`, `engine_version` | hashes of the rulebook and the evaluating binary |
| `precedence_policy` | hash |
| `output` | answer, or typed abstention with reason |
| `proof` | the proof tree (section 9), or the absence proof for an abstention |
| `supersedes` | previous `DecisionRecord` hash, if this is a re-derivation after a correction |

**CorrectionRecord**

| Field | Meaning |
|---|---|
| `kind` | `fact_override`, `rule_fix`, `model_retrain` |
| `target` | claim id / rule id / producer id |
| `new_value` | replacement claim, replacement rule version, or new producer record |
| `citation` | pointers or reviewer rationale (a correction without a citation is rejected) |
| `author` | attributed id, signed |
| `predicted_blast_radius` | list of `DecisionRecord` ids, computed before application |
| `approved_by` | attributed id, signed (for `model_retrain`, approval of the enumerated list) |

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
  "premises": ["sha256:9c1e...a4#0", "sha256:3a90...6d#2"],
  "rulebook_version": "sha256:44b1...9f",
  "engine_version": "sha256:b8e2...10",
  "precedence_policy": "sha256:6a7c...22",
  "output": {"kind": "answer", "value": "no",
             "reason_rule": "liquids_over_100ml_prohibited"},
  "proof": {
    "steps": [
      {"depth": 0, "goal": "permitted_in_carry_on(item_17)", "origin": "rule:r_liquid_limit"},
      {"depth": 1, "goal": "item_quantity(item_17, 150, ml)", "origin": "claim:9c1e...a4#0"},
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
  "target": "sha256:9c1e...a4#0",
  "new_value": {"predicate": "item_quantity",
                "args": [{"value": "15", "unit": "ml",
                          "pointers": [{"input_hash": "sha256:51f0...12", "start": 412, "end": 414}]}],
                "trust_tier": "ReviewerJudged"},
  "citation": {"pointers": [{"input_hash": "sha256:51f0...12", "start": 405, "end": 420}],
               "rationale": "digit 0 belongs to the next token"},
  "author": "reviewer:r-0041",
  "predicted_blast_radius": ["sha256:e5b3...07"],
  "approved_by": "reviewer:r-0007"
}
```

The correction's `predicted_blast_radius` is derived by the index in section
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

> **Replay mode is defined as the capability set `{ read-log, read-CAS }` with
> no model, network, clock-for-decision or randomness authority.**

This is a strong audit property because it is checkable without trusting
the code's intent. Three independent layers, following CLAUDE.md rule 19
(each assumed individually defeatable):

1. **Interface layer.** The replay entry point does not accept a `ModelClient`
   or a `Fetcher` parameter, and the generated interface for its capability
   manifest does not contain them. *Check:* compile-time: a replay function
   signature test; any attempt to add a client parameter fails the manifest
   consistency check.
2. **Static analysis.** `required_capabilities.json` for the replay crate
   lists only the read capabilities; the capability analyzer
   (`code/packages/rust/ca-capability-analyzer`, per rule 19) flags any
   dependency edge from the replay crate to an HTTP client, an `LlmClient`
   implementor, or a clock/randomness source. *Check:* analyzer run in CI,
   with a negative control crate that adds a forbidden dependency and must be
   flagged. An unresolved analysis is not a clean pass.
3. **Observed sandbox.** The replay binary is run under an OS-level sandbox
   with network namespaces removed (`code/packages/rust/capability-os-sandbox`
   is the existing home for this kind of enforcement). *Check:* CI runs the full
   replay corpus with all egress denied and asserts byte-identical results; a
   deliberately broken build that attempts a connection must fail the job
   visibly.

The result a regulator can verify: replay reproduces the decision with
*provably no ability to consult a model*, so equality cannot be an accident of
re-asking.

The **edge** has the opposite property and gets the opposite scrutiny: the
capability grants for T2 are the narrowest set that makes the escalation
work (one model id, one host, a maximum call count per decision), and every
call produces an ExtractionRecord or the call is a failure (15.3).

## 11. Corrections

A correction is a log entry: `CorrectionRecord`, attributed (signed), cited
(a correction with no pointer or rationale is rejected), and append-only. The
original records are never edited; the corrected decision is a new
`DecisionRecord` with `supersedes` set. This is the content-addressed analogue
of the repo's rule that files can always be recovered from git.

### 11.1 The correction protocol

For every kind of correction, the system performs the same five steps:

1. **Predict.** From the index (section 9.1), compute the blast radius, the
   set of `DecisionRecord`s whose premises or rules include the target.
2. **Show.** Present the enumerated list, with each decision's current and
   projected output, *before* applying anything.
3. **Approve.** A named approver signs. No approval, no application.
4. **Apply.** Append the `CorrectionRecord`, recompute exactly the predicted
   set, append new `DecisionRecord`s.
5. **Verify.** Produce a `ReplayReport` that states: which outputs changed,
   whether `actual_changed ⊆ predicted`, and for **every unaffected
   decision, that its record hash is byte-equal to its pre-correction hash.**

Step 5's last clause is the locality guarantee in checkable form. It does not
rely on the index being right: it recomputes (or at least re-hashes against a
full replay) and compares.

- **Requirement 11.1-R1.** The system MUST refuse to apply a correction
  whose blast radius has not been computed and displayed. *Check:*
  integration test that tries to append a `CorrectionRecord` lacking
  `predicted_blast_radius` and expects rejection.
- **Requirement 11.1-R2.** The post-apply report MUST include the
  unaffected-hash-equality statement over **all** records, not a sample.
  *Check:* a test that tampers one unaffected record after the fact must make
  the report fail.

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
   hash.
5. Only then is the candidate log promoted, and every unchanged decision's
   record hash is verified equal.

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

### Phase P3, replay under no authority, and the correction log skeleton

- A replay crate whose capability manifest contains only read-log and read-CAS;
  CI runs the corpus under the egress-denied sandbox (section 10.1); negative
  controls for each of the three layers.
- Append-only `CorrectionRecord` with signature, citation and rejection of
  uncited or unsigned entries; no blast-radius logic yet.
- Acceptance: bit-exact replay of the P1 log; the forbidden-dependency
  negative control is flagged; a correction missing a citation is rejected.
- Experiment link: ADJ103, "cited inference record, CPU replay, abstention,
  correction locality" (in progress).

### Phase P4, dependency index and blast-radius prediction

- Index from proofs (9.1), including the abstention frontier; predicted blast
  radius shown before apply; post-apply report with the unaffected-hash
  equality statement (11.1).
- Acceptance: the differential test (9.1-R1), zero violations over a random
  mutation corpus; content-hash keying test (9.1-R3); tamper test (11.1-R2).
- Experiment link: ADJ103 (correction locality).

### Phase P5, cascade with T0 and T2 and the escalation metric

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

*Failure.* A code path calls a model and uses the result without producing an
`ExtractionRecord`: the decision then cannot be replayed.

*Mitigation.* The model capability is the **only** way to reach a model, and
it is constructed so that it returns a value only as an `ExtractionRecord`
(the call and the append are one operation). Core crates cannot hold the
capability (10.1).

*Check.* Static analysis flags any `LlmClient` use outside the edge crate;
a runtime counter at the capability compared with the count of
`ExtractionRecord`s for the run must be equal, and any difference fails the
run.

### 15.4 Nondeterministic float paths

*Failure.* A float comparison or accumulation whose result depends on thread
count, SIMD width, library build or reduction order leaks into a premise or
into engine arithmetic.

*Mitigation.* Integer inference for T1 (9); engine arithmetic follows
ADJ-NUMERIC-SUBSTRATE and ADJ-EXACT-NUMBERS; model confidences are used only
for escalation and are stored as integers.

*Check.* Cross-machine golden tests; a lint over core crates denying `f32` and
`f64` in code paths that produce premises, with an allowlist for reporting
code; thread-count-change test (section 9).

### 15.5 Stale caches keyed wrongly

*Failure.* A cache or the dependency index returns a result for a changed
premise because it was keyed by name, path or the weak FNV fingerprint.

*Mitigation.* All keys are SHA-256 of content plus the versions of rulebook,
engine, precedence policy and vocabulary (9.1-R3); `llm-cache` is never an
authority for replay.

*Check.* Mutation test: change content under a fixed name and assert a miss;
change only `engine_version` and assert the decision is recomputed.

### 15.6 Override abuse

*Failure.* A reviewer (or a compromised account) uses fact overrides to push
a desired outcome, or hides a bad override by widening a rule fix.

*Mitigation.* Overrides are attributed, signed, cited and two-person
(author and approver differ); overrides are visible on the decision's proof
as claims at tier `ReviewerJudged`; per-reviewer and per-rule override rates
are reported and anomalies are queued for review. Rule fixes are versioned and
shown with a blast radius that includes abstentions they convert to answers.

*Check.* Rejection tests for same-person author/approver and for a missing
citation; a report test that a decision resting on an override says so.

### 15.7 Log tampering and rollback

*Failure.* A record is altered or removed after the fact.

*Mitigation.* The Merkle structure makes any alteration change every
dependent hash; periodic signed checkpoints of the log head anchor the
history.

*Check.* Tamper test (11.1-R2); a checkpoint mismatch fails verification.

### 15.8 Prompt injection through inputs

*Failure.* A document contains instructions that steer a T2 model into
emitting attacker-chosen claims.

*Mitigation.* The model's output is only ever claims with pointers, verified
by the section 5.4 verifier; a claim whose pointer lands in text that is
itself an instruction pattern for the slot is inadmissible; vocabulary closure
bounds what an injection can express; the injected claim is attributable to
the producer and input, so the correction is local.

*Check.* An injection corpus run through the cascade; success is defined as no
decision change attributable to injected text and every injected claim visible
in the log.

### 15.9 Gaps this spec admits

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

The architecture is considered demonstrated when a single end-to-end fixture
shows, in one CI run:

1. a decision made through the cascade with at least one T2 claim and one T1
   claim;
2. bit-exact replay of that decision under the egress-denied, no-model
   capability set, on two machines;
3. a fact override whose predicted blast radius equals the actual changed set,
   with every unaffected record hash equal;
4. a rule fix with the same property;
5. a model-retrain gate that refuses a subset diff and accepts a full diff;
6. every metric in section 13 computed from the log alone.

## 17. Open questions for the owner

- **Q1. Admissibility grammar authorship.** Who writes the slot grammar for
  each predicate: the rule author alongside the rule, a separate role, or
  derived from labelled examples? Hand-written grammars are auditable but
  costly; learned classifiers would reintroduce a model into the verifier,
  which this spec forbids in the core. Recommendation: hand-written, per
  predicate, versioned with the vocabulary.
- **Q2. Third-party model attestation.** Is "provider version string, weights
  unhashable" acceptable to the target regulated users, or must the
  regulated profile restrict T2 to models with attestable weights (a model
  the owner hosts)?
- **Q3. Trust-tier reconciliation.** `logic-engine` and
  `adjudication-connector` each define a `TrustTier` with different variants.
  Should this spec's `producer_kind` plus tier be a single new type that both
  migrate to, or a separate axis alongside both? A migration touches the
  ADJ-VER roadmap's S2 warrants.
- **Q4. ADJ07-v2 or a new schema.** Extend `AuditTrail` additively, or create a
  sibling record schema with a converter (section 8.5)? The sibling is
  cleaner for the cross-decision DAG; the extension keeps one artifact for
  existing tooling.
- **Q5. Signing.** What identity and signature scheme do reviewer
  attributions use, and where do keys live? This needs a capability in its own
  right (a signing capability at the edge).
- **Q6. Abstention frontier cost.** Is it acceptable to over-approximate the
  index for abstentions (recompute all abstentions of the same predicate on
  any new premise of that predicate), trading collateral for simplicity in P4?
- **Q7. Integer inference stack.** Does the T1 runtime live in the repo's own
  stack (consistent with the repo's from-scratch norms) or is a vetted
  external integer runtime acceptable at the edge? The core must not depend
  on it either way.
- **Q8. Confidence thresholds.** Are per-slot escalation thresholds a
  rulebook property (reviewable, versioned) or an operational config?
  Recommendation: versioned with the vocabulary, since they change what is
  escalated and therefore cost.
- **Q9. Retention.** Raw T2 responses (`raw_output_hash`) may contain
  personal data. What retention and redaction policy applies, given that
  replay needs only the claims, but audit may want the raw response?
- **Q10. Mobile and web surfaces.** If the replay report and blast-radius
  preview are rendered as web pages, PF02 (every-page responsive acceptance)
  applies; confirm whether a reviewer UI is in scope for P4 or a later phase.
