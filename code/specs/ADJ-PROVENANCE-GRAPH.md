# ADJ-PROVENANCE-GRAPH — byte-provenance graphs from a small CPU extractor

**Status:** spec-first. This is the graph format of
[ADJ110](data/adj110-vaers-myocarditis/README.md), written as a general spec so that
later experiments reuse it. No code exists yet; the staging is in section 10.

**The owner's direction, which this spec implements:** simple facts are a good starting
point, but complex documents will be graphs. A simple fact should become a very flat
tree. More specialised text should become a richer graph. The ADJ language reasons over
the graph, including constraint solving.

---

## 1. Why

ADJ107 and ADJ109 read VAERS narratives with a small byte-level extractor that runs on
CPU. Each output is a **flat list** of facts `{kind, span, attributes}`. That was enough
for one fact (time to onset) and for one-place criteria (was the patient hospitalised).

Clinical text is relational. Take this invented, illustrative sentence:

> Troponin I 2.3 ng/mL (ref < 0.04) on 5/3, 2 days after dose 2; his father had an MI.

A flat list cannot say which value belongs to which test, which limit belongs to which
value, which date belongs to which measurement, or that "MI" is about the father. Each
of those is a link between spans. A rulebook that grades a case definition needs
exactly those links. The reason is that the definition says things like "troponin above
the upper limit of normal" and "symptoms after vaccination".

So the extractor must emit a **graph**. Every node and every edge points at the bytes it
was read from. The ADJ engine then reasons over the graph, and solves constraints over
its values, with provenance preserved.

## 2. What already exists (reuse map)

Almost all of this is built or specified already. The one gap is the small extractor.

| Piece | Where | Status | Used here for |
|---|---|---|---|
| IR nodes and edges with byte spans, polarity, modality, `Contains`, `Discarded` | `adjudication-ir` (`IRNode`, `IREdge`, `Span`) | implemented (Rust) | the data model (section 3) |
| Hierarchical decomposition: Document → Sentence → Phrase → Claim → TypedComponent | [ADJ25](ADJ25-hierarchical-decomposition.md) | implemented and benchmarked, with an LLM decomposer | the containment tree (3.1) |
| Byte accounting at every layer: nothing is dropped silently | [ADJ51](ADJ51-byte-recursive-provenance.md) | specified, with worked cases | coverage (4, V9) |
| A byte-grounded graph that lowers to adj-lang facts and rules | [ADJ-ARGUMENT-IR](ADJ-ARGUMENT-IR.md) | spec | lowering (6), origins (3.3) |
| Dimensional values (quantity, date, duration) and a constraint solver with provenance | [ADJ-CONSTRAINTS](data/adj-language-expansion/ADJ-CONSTRAINTS-DESIGN.md), `adj-constraint-solver` | **implemented** (C1, C2) | values (3.4), solving (6.2) |
| A store of decomposed sources, built once and reused | [ADJ41](ADJ41-decomposed-source-ir-store.md) | spec | later (9) |

**The gap.** Every graph-shaped design above assumes a large LLM as the decomposer. The
small extractor that ADJ107 and ADJ109 proved on CPU emits a flat list. It has never
emitted the IR. Three more pieces are missing:

* a serialization of the IR that the Python experiments and the Rust crates can share;
* a lowering from extractor output to rulebook facts that keeps relations;
* a proof that the flat case is a special case, with nothing lost.

## 3. The model

A provenance graph (PG) over a document `D` (a byte string, identified by its sha256) is
an `adjudication-ir` document. This spec fixes how a small extractor fills it.

### 3.1 Two layers

1. **The containment tree.** `Document → Sentence → Mention` through `Contains` edges,
   as in ADJ25, or `Document → Section → Sentence → Mention` for a document made of
   several fields (PG-1.1). Each child's span lies inside its parent's. This layer is
   deterministic: the document layout gives the sections, a segmenter produces the
   sentences, and the extractor produces the mentions.
2. **The semantic layer.** Typed edges between mentions, such as "result of", "measured
   on", "about subject" or "after event". This is where relations live.

**A simple fact is the flattest possible graph:**

```
Document ─Contains→ Sentence ─Contains→ Mention(type=hospitalised, polarity, ...)
```

There are no semantic edges. An ADJ109 fact is exactly this shape (8, PG-2).
Specialised text adds mention types, value nodes and edges. The format does not change.

### 3.2 Nodes

| Field | Meaning |
|---|---|
| `id` | unique within the document; `n<k>` for nodes, `e<k>` for edges (`k` a decimal number, no leading zeros), so ids are safe Adj-Lang atoms and sort numerically |
| `kind` | an `adjudication-ir` `NodeKind`: `Document`, `Section` (a field of a multi-field document, PG-1.1), `Sentence`, `Fact` for a typed mention, `Quantity`, `TimeRef`, `Entity`, `Uncertainty` for an untyped mention (3.5), or `Discarded` |
| `type` | the task's closed vocabulary, for example `troponin_test`, `chest_pain` or `hospitalised`; recorded in `metadata["adj.type"]` |
| `spans` | byte spans `[start, end)` into `D`; non-empty for every node except `Document` and synthesized `Entity` nodes |
| `polarity` | `Affirmed`, `Denied` or `Uncertain` (IR `Polarity`) |
| `modality` | IR `Modality`: `Present`, `Past`, `FamilyHistory`, `RuledOut`, `Hypothetical`, ... |
| `value` | for `Quantity` and `TimeRef` nodes, a dimensioned value (3.4) |
| `origin` | `extracted`, `structural` or `inferred` (3.3) |
| `score` | the extractor's mean probability over the span; informational, read only by thresholds that are fixed in advance. A decimal string in [0, 1] with no trailing zeros (`"0.91"`, never `"0.910"`), so one score has one spelling |

A `Section` is structural, like a `Sentence`. Its span is the field's bytes, never the
field's header line, and its type is the field's name from the task schema (ADJ110:
`symptom_text`, `lab_data`, `history`, `cur_ill`). It is not a mention: V2 does not test
its ends for word boundaries (a field cut at a byte cap may end inside a word), and V9
does not count its bytes as accounted for, so header lines stay in the V9 measure.
(`adjudication-ir` documents its own `Section` spans as covering meta-text such as a
heading. A PG `Section` covers the content instead, so that "this mention is in
`LAB_DATA`" is exactly the containment V4 already checks.) Builders give it origin
`structural`; as for every kind, the verifier does not check a node's origin.

The subject (patient, another person, unknown) is an edge to an `Entity` node, not an
attribute. "His father had an MI" makes an `about_subject` edge from the MI mention to
an `Entity(father)` node whose span is "his father".

### 3.3 Edges and their origins

| Field | Meaning |
|---|---|
| `id`, `from`, `to` | endpoints are node ids |
| `rel` | an IR `EdgeRelation` where one fits (`Contains`, `Before`, `After`, `During`, `SameAs`, ...); otherwise a task relation in `metadata["adj.rel"]` with `EdgeRelation::Refers` |
| `cue_spans` | the bytes that signal the relation, such as "on", "after", "his", "ref <" (the IR rule: an edge cites its marker, not its endpoints) |
| `polarity`, `modality` | as for nodes; `Inherit` is not allowed on edges (IR rule) |
| `origin` | see below |

Every edge says how it was made:

* **`extracted`:** the relation is signalled by cue bytes, and `cue_spans` cites them.
* **`structural`:** the relation comes from layout alone. Examples are a number
  directly followed by a unit, or a value inside parentheses after a test name.
  `cue_spans` cites the bytes between the endpoints, which may be empty.
* **`inferred`:** the extractor proposes a link that no bytes signal. It is allowed but
  marked. The rulebook decides how much to trust it, and the derivation shows the
  origin. Nothing inferred passes as extracted.

### 3.4 Values: the extractor reads, the engine computes

A `Quantity` or `TimeRef` node carries a value in ADJ-CONSTRAINTS form:
`quantity(magnitude, unit)`, `date(y, m, d)`, `duration(n, days)`. The magnitude is an
exact decimal string and is never a float.

* **Parsing is deterministic code.** A unit table and a date reader turn the cited
  bytes into a value, and the parse can be re-run from the span (V7).
* **The extractor never compares or computes.** It does not emit "above the limit" or
  "2 days later". Comparisons, differences and unit checks are the engine's job, with
  dimensional typing, so every computed result has a derivation. A narrative's own
  words, for example "elevated", are a separate `Fact` mention, kept distinct from any
  computed comparison.

### 3.5 Extractor abstention

When the extractor sees text that looks like a finding but cannot type it, it emits an
`Uncertainty` node over those bytes with `metadata["adj.type"] = "untyped"`. It never
drops the text silently. The rulebook can treat an untyped mention near a criterion as
grounds for typed abstention rather than "absent". This keeps the rule "abstain rather
than hallucinate" in the extractor as well as in the rulebook.

## 4. Invariants (a deterministic verifier, fail-closed)

A graph is rejected, and nothing downstream runs on it, unless every check passes. Graphs from LLM arms and teacher models are untrusted input and pass the same checks:

| | Check |
|---|---|
| V1 | Every span is inside `D`, has `start < end` and sits on UTF-8 boundaries. |
| V2 | Every `Fact`, `Quantity` and `TimeRef` span starts and ends on a word boundary. This is the ADJ109 2c–2e lesson: fragments are errors, not mentions. |
| V3 | Ids are unique, and every edge endpoint exists. |
| V4 | `Contains` forms one tree rooted at the `Document` node, and each child span lies inside its parent's. `Contains` edges are `structural`. A `Document` contains `Section`, `Sentence`, `Entity` and `Discarded` nodes; a `Section` contains `Sentence` nodes; a `Sentence` contains mentions. A document uses sections throughout or not at all: if it has a `Section`, every `Sentence` sits in one (PG-1.1). No two `Section` nodes overlap: no byte is in two fields (one sweep over the sorted Section spans; touching spans do not overlap). Every one of these rules reports V4. Only the `Document` and synthesized `Entity` nodes have no spans, and a span-less `Entity` hangs directly off the `Document`. |
| V5 | Every `type` is in the task vocabulary, every enum value is in its enum, and every `rel` is allowed between its endpoint types by the task schema. A schema may also name **single-valued groups** of relations (timing: `Before` or `After`): a node has at most one outgoing edge from each group, so a view reading that attribute is a function, not a guess. Type words are distinct across kinds, so a type alone tells its kind. |
| V6 | `extracted` edges have non-empty `cue_spans`; `inferred` edges have none. |
| V7 | Re-parsing a value node's span gives the recorded value. |
| V0 | The graph is bound to its document: `doc_sha256` and `doc_len` equal the sha256 and length of the `D` the verifier was given. |
| V8 | Limits hold, and the input-size limits are enforced **before or during parsing**, not after, because graphs from LLM arms and teachers are untrusted input. Limits: a byte-size cap on the PG-JSON, a nesting-depth cap, caps on spans per node and on string lengths, at most `N_max` nodes and `E_max` edges per document (fixed per task), and no edge linking nodes in different documents. |
| V9 | Byte accounting: the number of bytes covered by no mention or `Discarded` node is recorded. It is a reported measure, not a gate, because narratives are mostly irrelevant text. It is never hidden. |
| V10 | The canonical serialization (5) round-trips byte for byte, and its sha256 is the graph's digest. The verifier requires its input to *be* canonical: a graph written with other whitespace or order is rejected, not normalised. |

Every check has a negative-control test, a graph built to fail that one check.

## 5. Serialization (PG-JSON)

Canonical JSON: UTF-8, sorted keys, no insignificant whitespace, integers for offsets,
strings for magnitudes.

* **Top level:** `{"pg": 1, "doc_sha256": ..., "doc_len": ..., "nodes": [...], "edges": [...]}`.
* **Order:** nodes sorted by `(first span start, first span end, id number)`, with
  span-less nodes first, and edges by id number, so the same graph always serializes to
  the same bytes. Optional fields (`value`, `score`) are omitted when absent, never
  `null`. No floats appear anywhere.
* **Values:** `{"t":"quantity","mag":"0.04","unit":"ng_per_ml"}`,
  `{"t":"date","y":2021,"m":5,"d":3}` or `{"t":"duration","n":"2","unit":"days"}`.
  Magnitudes are decimal strings exactly as the document wrote them.
* **No text:** a PG-JSON file carries offsets, never document text. Under the privacy
  rules a narrative's graph is still per-report output: it is written through
  `open_private` and never committed.
* **The map to the IR:** PG-JSON maps one to one onto `adjudication-ir`'s `IRDocument`.
  Fields the IR keeps in `metadata` (`adj.type`, `adj.rel`, `adj.origin`, `adj.value`)
  appear as top-level fields in PG-JSON.

## 6. Lowering to adj-lang

### 6.1 Facts

A verified graph lowers to ground facts. Spans stay with the reader, and ids are the key
back to them, as in ADJ109's rulebook:

```
node(Doc, Id, Type, Polarity, Modality, Origin).
value(Doc, Id, quantity(Mag, Unit)).      % or date(Y, M, D), duration(N, days)
edge(Doc, EdgeId, Rel, From, To, Origin).
```

A derivation names node and edge ids, and the reader turns them into byte spans. So
every leaf of an explanation is a cited span, or a marked `inferred` edge.

### 6.2 Rules and constraints

Task rules match patterns over nodes and edges. Comparisons and date arithmetic go
through ADJ-CONSTRAINTS (implemented), for example:

* `troponin above limit` means a `result_of` path ending in a `Quantity`, a
  `limit_of` path ending in a reference `Quantity` of the same dimension, and the solver
  proving `value > limit`;
* `onset after dose` means `date(onset) − date(dose)` is a `Duration` in a given window.

Infeasible or untyped comparisons, such as mg/dL against ng/mL with no conversion fact,
are refused with a certificate. They are never guessed.

### 6.3 Flat facts are a view

ADJ109's rulebook reads `fact(Case, Id, Kind, Polarity, Subject, Timing, Setting)`. In
the graph path, view rules derive `fact/7` from `node/6` plus three attribute edges, and
the ADJ109 rulebook runs unchanged. PG-2 (10) proves the two paths give the same
decisions.

| Flat field | Graph form | Default (no edge) |
|---|---|---|
| Kind | the `Fact` node's type | |
| Polarity | the node's polarity (`Affirmed`/`Denied`/`Uncertain` for ADJ109's affirmed/negated/uncertain) | |
| Subject | `about_subject` edge to `Entity(other_person)` or `Entity(unknown_subject)` | patient |
| Timing | `Before` or `After` edge to `Entity(vaccination)` | unknown |
| Setting | `in_setting` edge to `Entity(er_setting)` or `Entity(observation_setting)` | none |

The defaults are ADJ109's own (a mention is about the patient unless a cue says
otherwise), so a default needs no edge, and the simplest report is exactly the flat tree
of 3.1. The view writes each default with negation as failure over the edge, which keeps
the rules stratified. An attribute edge whose cue bytes were located is `extracted` and
cites them; one without is `inferred`. The setting edge was added during PG-1: the first
draft of this section named only the subject and timing edges.

## 7. The extractor that emits a PG

It stays small, CPU-only and extraction-only. It points into the input and never
generates text.

* **Mentions.** The ADJ109 byte-level encoder (about 0.7M parameters), with span tagging
  that is word-aware from the start. Majority-of-word snapping (ADJ109 19) is built into
  the training targets and the decoder, not added afterwards.
* **Values.** Deterministic readers for numbers, units and dates over the mention bytes.
* **Relations.** A small head scores pairs of mentions in the same sentence, or within
  `K` bytes of each other, and outputs a relation or `none`. Its inputs are the two
  pooled span vectors, a distance bucket and the pooled bytes between them. It also
  predicts whether the link is signalled by a cue word. A predicted relation becomes an
  edge whose origin is set by the verifier from that cue signal (3.3).
* **Shared backbone.** One encoder with a small head per task. Fixing one task's head
  cannot move another task's decisions, and replay plus a diff prove it. Whether a
  shared backbone beats separate models is an experiment in ADJ110, phase 5.
* **Training labels**, under the owner's terms rules:
  * licensed real text plus deterministic code, giving silver mentions, values and
    structural edges;
  * a local, permissively licensed open-weights model as a teacher, on train only;
  * the owner and clinicians.

  Claude writes code, prompts, reviews and audits. It never writes training text or
  labels.

## 8. Correction and blame

Every decision records:

* the rulebook version;
* the extractor weight digests;
* the graph digest;
* the derivation: rule ids, node and edge ids, and spans.

When a clinician marks a decision wrong, the record blames one layer:

| Layer | Evidence in the record | Fix |
|---|---|---|
| a node (missed, fragment, wrong type) | the cited span, or its absence near an `untyped` node | lexicon, labels, retraining |
| an edge (wrong link, missing link) | the edge, its origin and its cue span | relation labels, cue rules |
| a value parse | V7's re-parse | the deterministic reader |
| a rule | the rule id that fired, or a missing rule behind a typed abstention | edit the rule |
| the gold label | the trace is right, and the label disagrees | correct the label |

Before a fix merges, the whole corpus is re-run, and the exact set of decisions that
change (its blast radius) is reported and reviewed against a regression set of
adjudicated cases. ADJ110 phase 4 measures this loop.

## 9. Not in scope yet

* **Open-vocabulary decomposition of any document.** Vocabularies are per task. The
  route to general decomposition is a ladder of tasks on a shared backbone (ADJ110 13).
  The general version will be claimed only if that ladder's scaling curve supports it.
* **Cross-document links.** Graphs are one document each for now. The ADJ41 store and
  `SameAs` across documents come later.
* **Replacing the LLM decomposer of ADJ25.** The small extractor emits the same IR, so
  the two can be compared on the same documents.

## 10. Staging

Each stage is its own PR: spec sync, tests, code, security review.

| Stage | Content | Needs new data? |
|---|---|---|
| PG-1 | A Python reference: PG-JSON reader and writer, the V0–V10 verifier with a negative control per check, lowering to adj-lang facts (6.1), and the `fact/7` view (6.3). It lives in ADJ110's directory (`pgraph/`) and becomes a package once it has a second user outside ADJ109 and ADJ110. **Done:** 102 tests, 99% line coverage; the Adj-Lang view is also run through the real engine when `ADJRUN` is set. | no |
| PG-2 | The equivalence proof: ADJ109's flat facts for all 5,209 dev reports go through the graph path (to PG-JSON, verify, lower, view, the unchanged rulebook), and every decision, criterion and rejection reason must match the flat path. A negative control (a view rule broken on purpose) must fail. **Done** (`pgraph/pg2_equivalence.py`, `results/pg2_equivalence.json`): 5,209 of 5,209 dev graphs pass V0–V10. Python view and Adj-Lang view (real `adjrun`) agree with the flat path on 5,209 of 5,209. Each broken-view control finds 38 mismatches. | no (2019 dev, already local) |
| PG-3 | **The Rust implementation becomes the primary one** (10.1): a zero-dependency crate with the reader, writer, verifier, lowering and comparison stage, plus a `pgraph` executable for every platform CI builds. Python stays as the independent second implementation; a cross-check on a generated corpus of valid and invalid graphs must agree byte for byte. **Done** (`code/packages/rust/adj-provenance-graph`, `pgraph/pg3_crosscheck.py`, `results/pg3_crosscheck.json`): on 24,012 synthetic graphs (12,000 valid, 12,012 single mutations in 98 classes over V0–V10 and both schemas), Rust agrees with Python on all 24,012, including 496,987 lowered lines and 2,806 `cmp` lines. The V5-skipping control disagrees on 1,246. The crate has 98.5% line coverage. Divergences from this plan are listed at the end of 10.1. | no |
| PG-1.1 | **Sections** (ADJ110 5.3): the `Section` kind and the V4 rule above, in the Rust crate and the Python reference together. The PG-3 cross-check gains mutation classes for sections (a section outside its document, a sentence crossing two sections, a mix of sectioned and unsectioned sentences, a section type outside the schema) and must still agree on every graph. Documents without sections, such as ADJ109's, are unchanged, so PG-2 reruns byte-identical. **Done:** the ADJ110 schema gained the four Section types (62 type words); ADJ109's is unchanged. Half the cross-check's ADJ110 documents are now sectioned, in the 5.3 header layout, and seven Section classes were added (105 in all; listed in 10.2). On the default corpus of 24,012 graphs Rust agrees with Python on all 24,012, including 697,105 lowered lines and 4,696 `cmp` lines; every aimed-at check fired on every case; the V5-skipping control disagrees on 1,242. PG-2 is rerun by the owner on the private dev graphs. | no |
| PG-1.2 | **The Section layout check** (10.2). It is driven by the schema, which gives each Section type its header text. A Section must start right after its header and end at the next separator; each type occurs once, in order; and in a sectioned graph every document-level node with spans lies inside a Section. It goes into Rust, Python and the cross-check, with negative controls. It must land before any rule reads Section membership. | no |
| PG-4 | The relation head in the extractor, trained in ADJ110 phase 2. | yes (ADJ110) |

### 10.1 PG-3: Rust is the primary implementation

The owner's direction: the provenance-graph stack should be fast, free of outside
dependencies, and shipped as executables on every platform. The engine is already Rust
(`adj-lang`, `adjudication-ir`, `adjrun`). PG-3 moves the graph layer there too.

**The crate.** `code/packages/rust/adj-provenance-graph` (library `adj_provenance_graph`)
uses only repository crates and `std`:

| Need | Repository crate |
|---|---|
| node kinds and edge relations (3.2, 3.3) | `adjudication-ir`: the closed `NodeKind` and `EdgeRelation` enums, so the vocabulary is not copied |
| PG-JSON parsing with a depth cap (V8) | `coding_adventures_bounded_json`: duplicate keys are kept, so the reader rejects them itself |
| ~~the graph store: stable edge ids, parallel edges~~ | ~~`multi-directed-graph`~~ not used (see "As built" below) |
| `doc_sha256` | `coding_adventures_sha256` |

The library holds no host authority (CLAUDE.md 16 and 17). It takes bytes and returns
values, and it never opens a file, reads the clock or the environment. Its
`required_capabilities.json` is empty.

**The library's surface** mirrors the Python reference, one module each:

* `model`: `Node`, `Edge`, `Graph`, `Value` (magnitudes stay decimal strings), `Limits`
  (the same defaults);
* `schema`: `Schema` as data, read from a schema JSON file (below), and checked as in
  Python (type words distinct across kinds; `Contains` is not a schema relation;
  functional groups name known relations);
* `json`: the canonical writer (5) and the strict reader. Strict means a size check
  before parsing, the depth cap, and refusing duplicate keys, floats and unknown fields;
* `verify`: V0 to V10, collecting every failure. Each failure carries its check code
  (`V0` … `V10`) and a message. A successful check returns a `Verified` graph, the only
  input that lowering and comparison accept;
* `lower`: the `node/6`, `value/3` and `edge/6` facts of 6.1, as Adj-Lang text;
* `compare`: the comparison stage (ADJ110 6.4a). Exact decimal comparison on the
  magnitude strings, with no floats, and only for limits in the same unit.

**Schema files.** Each task schema is written once as JSON, then read by both
implementations, so neither keeps its own copy:

```json
{"name": "adj110", "types": {"Fact": ["chest_pain", ...], ...},
 "rels": {"result_of": [["result_value", "troponin_test"], ...], ...},
 "functional": [["about_subject"], ["result_of"], ["limit_of"]]}
```

The Python `Schema` gains `from_json`, and the ADJ109 and ADJ110 schemas are generated
into `schemas/*.json`. A test checks that each generated file equals the Python
definition.

**The executable.** `pgraph` lives in the same crate (`src/bin/pgraph.rs`) and is the
application boundary: it reads the files named on its command line and writes to
stdout. Its subcommands are:

| Command | Output |
|---|---|
| `pgraph verify --schema S --doc D --graph G` | a JSON report `{"ok": …, "failures": [{"code": …, "message": …}]}`; exit status 0 or 1 |
| `pgraph canon --schema S --doc D --graph G` | the canonical PG-JSON of a verified graph |
| `pgraph lower --schema S --doc D --graph G --atom A` | the Adj-Lang facts |
| `pgraph compare --schema S --doc D --graph G --atom A` | the `cmp/4` facts |
| `pgraph batch --schema S` | JSON lines in (`{"doc_hex": …, "graph": …, "atom": …}`), one JSON result per line out |

The binary's `required_capabilities.json` declares reading the named files, stdin and
stdout. Each platform's executable is the `cargo build --release` output on the CI
machines for Linux, macOS and Windows, which already run every Rust package. A release
workflow that attaches the three binaries to a tag is a later step (PG-3b).

**The cross-check.** `pgraph/pg3_crosscheck.py` in ADJ110 generates a seeded corpus of
graphs over synthetic documents. Half are valid. The other half are the valid ones with
one mutation each, at least one mutation per check, V0 to V10. Both implementations
then run on every graph, and these must agree exactly:

* the set of failure codes;
* the canonical bytes, for a valid graph;
* the lowered facts and the `cmp` facts, for a valid graph.

Messages may differ. A negative control is a Rust build with one check disabled, chosen
by a test-only feature. It must produce disagreements. The results file holds counts
only.

**Speed.** On the ADJ109 dev graphs from PG-2, which are local and private, the
results record throughput for both implementations (graphs per second, one core). They
hold counts and timings only. *(Done; see "As built".)*

**What stays in Python.** The Python reference stays as the second implementation for
the cross-check, along with the PG-2 harness and ADJ110's builders. Python remains the
reference for the semantics, the verifier included, until the cross-check passes. After
that, the Rust crate is the implementation that runs, and any change to the format is
made in both implementations in the same PR, with the cross-check rerun.

**As built (PG-3).** Where the implementation differs from the plan above, and why:

* **`multi-directed-graph` is not used.** Its `add_node` merges a duplicate id and its
  `add_edge` creates missing endpoints. Either would hide a V3 failure (duplicate ids,
  dangling edges) before the verifier saw it. Its queries also clone edges and carry
  `f64` weights PG has no use for. The verifier needs only id maps and the `Contains`
  parent map. Lowering and comparison are linear scans in canonical order. Plain
  `Vec`s and `HashMap`s do all of it. The crate depends on `adjudication-ir`,
  `bounded-json` and `sha256` only.
* **The crate's `required_capabilities.json` is not empty.** The library and the
  executable are one package. The library still takes no host services, and the value
  reader is injected. The file declares only what `pgraph` does: read the files named on
  its command line (each through a size cap), read stdin in `batch` mode, write stdout.
* **Rules pinned down in both implementations.** These are where Python's behaviour on
  hostile input could not be matched without copying CPython internals:
  * an integer outside the signed 64-bit range is V8;
  * a string holding a lone surrogate is V8;
  * the canonical order uses an id's ASCII digits only (`id_number`). Python's `int()`
    also took signs, spaces, underscores and non-ASCII digits. An id with no number has
    no canonical form (V10).
  Python's `loads` gained the first two rules, and its sort the third. No valid graph
  changes.
* **A bug fixed in both.** The reference's `compare.lower_cmp` did not check the
  document atom, so `c0), evil(x` was spliced into the program. Both implementations
  now refuse it, as `lower` already did.
* **The executable's reports carry more than the table says.**
  * `verify` also writes the digest and the V9 measure, and exits 2 on a usage or I/O
    error.
  * A `batch` line may give `graph_hex` in place of `graph` for bytes that are not
    UTF-8.
  * Each `batch` result line carries the code set, the V9 measure, the canonical
    rewrite of the parsed graph (valid or not), the canonical bytes, the digest,
    whether the atom was accepted, the lowered facts and the `cmp` facts. A malformed
    line gets `{"error": …}`.
* **The cross-check compares more than the three items above.** It also compares the
  V9 measure, the rewrite of every parseable graph (so the writer is tested on invalid
  graphs too), the digest and atom acceptance. It counts, per check, how often Python
  did report the aimed-at check, which was 100%. The library exposes this as
  `verify_and_rewrite`, which parses once and returns the report and the rewrite.
* **Quirks kept for equality.** Both noted in the code:
  * a `"score": null` is read as no score, and the graph then fails V10 because the
    writer omits it;
  * a document over its size limit is refused first, as in Python, and Rust then still
    parses the graph, only to produce the `rewrite` field. The code set is the same.
* **Speed on the ADJ109 dev graphs** (all 5,209 PG-2 graphs; local, timings only; one
  core):
  * Rust agrees with Python on every field of every graph: all 5,209 verify, 10,195
    facts are lowered, and there are 0 disagreements.
  * Python verifies, lowers and compares 7,172 graphs/s in process.
  * Rust does 36,576 graphs/s through `pgraph batch`, including process start and
    JSON-lines I/O, about 5 times faster.
  * The synthetic cross-check corpus is denser, with mutated and heavy cases: there,
    Python does 761 graphs/s and Rust 4,836.
* **No release workflow yet** (PG-3b, as planned). The crate is in the Rust workspace,
  so CI builds it on Linux, macOS and Windows.
* **Security review (PG-3).** Each fix has a negative test. Every fix to verification
  is made in both implementations, and the cross-check still agrees on 24,012 of
  24,012.
  * *Lowering trusts no check.* `lower` (and `lower_cmp`) checks every token against
    its slot's whitelist before writing it:
    * atoms for the document, types, task relations and units;
    * `n<k>`/`e<k>` for ids;
    * the closed enums for polarity, modality, origin and IR relations;
    * an exact decimal for a magnitude or count.

    A token that fails raises an error instead of being written. A build without V5,
    or a verifier bug, can then no longer turn a type such as `x), evil(y` into program
    text. Ids are checked before the canonical sort, so a bad id cannot make it fail
    (in Rust it would have panicked).
  * *The negative control cannot pass for the real verifier.* The `control-skip-v5`
    build refuses `canon`, `lower` and `compare` with exit status 2. It marks every report and
    batch line with `"control_build": true`. `BUILD` and `BUILD_windows` test it in its
    own target directory (`target/pg3-control`), so the shared `target/debug/pgraph`
    is never the V5-skipping build. In the cross-check, the control now disagrees on
    `lowered` for 524 graphs, not 806. 282 graphs that pass only because V5 is skipped
    are now refused by lowering, as Python refuses them at V5. The total stays at
    1,246.
  * *Schemas are capped, and V5 is linear.* Functional groups must be non-empty and
    pairwise disjoint, which also rules out duplicates. V5 then counts single-valued
    edges in one walk, through a relation-to-group map: O(E log E) where it was
    O(groups × E). The failures come out in the same order as before. Size caps, far
    above the real schemas:

    | cap | value | adj109 | adj110 |
    |---|---|---|---|
    | type words (all kinds) | 4,096 | 16 | 58 (62 since PG-1.1) |
    | relations | 1,024 | 4 | 8 |
    | `(from, to)` pairs (all relations) | 65,536 | 54 | 381 |
    | functional groups | 64 | 3 | 3 |

    These come on top of the schema-file caps: 1 MiB, nesting 8, no lone surrogates,
    and a schema name that is a word.
  * *Failure messages are capped.* Each check keeps at most 64 messages and then one
    summary, `... and N more Vk failures (64 messages are kept per check)`. The same
    text is used in both implementations. The set of failed checks and the V9 measure
    stay exact.
  * *`pgraph batch` checks sizes before decoding.* A document whose hex is over
    `max_doc`, or a graph (`graph` or `graph_hex`) over `max_bytes`, is answered from
    its length. Nothing is hex-decoded or copied first. The answer is the full path's,
    which a test compares line for line. A counting-allocator test fails if the decode
    or copy comes back.
  * *Smaller items.*
    * `covered_bytes` is crate-private and sums in `i128`.
    * `src/bin/pgraph.rs` has `#![forbid(unsafe_code)]`.
    * The fs read target `*` in `required_capabilities.json` is for paths named by
      the operator on the command line. The reason is in the crate README (CLAUDE.md
      rule 18).

### 10.2 PG-1.1: Sections, as built

Sections were added to both implementations in one change, with the cross-check rerun.
Where the build goes beyond the PG-1.1 row, and why:

* **Overlapping Sections are refused (V4).** The row named no overlap rule. Fields are
  disjoint byte ranges, so a byte in two Sections can only be a builder bug, and
  "which field is this mention in?" must have one answer. The check sorts every
  non-empty Section span by `(start, end, node index)` and sweeps once, keeping the
  furthest end seen and its node. It is O(S log S) and exact on whether an overlap
  exists. Nodes are told apart by index, so a duplicated id (V3) cannot hide an
  overlap. Two spans of one Section may overlap each other. Touching spans
  (`[a, b)` and `[b, c)`) do not overlap.
* **The containment table** is `Document → {Section, Sentence, Entity, Discarded}`,
  `Section → {Sentence}`, `Sentence → mentions`. So a Section under a Section, a
  Section under a Sentence, and a Section holding a mention or a `Discarded` node
  are all V4. An empty Section (no Sentence) is allowed. A document-level `Discarded`
  node may lie inside a Section's bytes.
* **"A section outside its document"** is read two ways, and both are tested: a Section
  that is not in the Document's `Contains` tree (V4), and a Section whose span runs past
  the end of `D` (V1).
* **Lowering is unchanged.** A Section lowers as `node/6` with its type (for example
  `node(c0, n4, lab_data, affirmed, present, structural)`), and its `Contains` edges as
  `edge/6`, exactly as a Sentence and its edges do. A mention's field is then a path of
  `contains` edges in the facts.
* **The cross-check.** Under a schema with the four Section types (ADJ110's), half the
  synthetic documents are sectioned: the four headers of ADJ110 5.3 in order, each field
  holding zero to three synthetic sentences, an empty field kept as its header and given
  no Section. Seven classes were added, three more than the row named:

  | class | aimed at | what it breaks |
  |---|---|---|
  | `section_outside_document` | V4 | the Section's `Contains` edge dropped, or coming from a Sentence or a mention |
  | `section_past_end` | V1 | the Section's span runs past the end of `D` |
  | `sentence_across_sections` | V4 | a Sentence runs into the next Section, or back into the previous one |
  | `mixed_sections` | V4 | a sectioned Sentence moved up to the Document, or one Section added to a flat graph of two or more Sentences |
  | `overlapping_sections` | V4 | a Section stretched over its neighbour, a neighbour starting where it starts, or a second Section over a field's bytes |
  | `section_type` | V5 | a type outside the schema's Section vocabulary |
  | `section_under_section` | V4 | a neighbour moved under a Section, or a new Section nested over one of its Sentences |

  On the default corpus (seed 20261218, 12,000 graphs per schema), against the PG-3 run:

  | | PG-3 | PG-1.1 |
  |---|---|---|
  | graphs (valid) | 24,012 (12,000) | 24,012 (12,000) |
  | mutation classes | 98 | 105 |
  | Rust agrees | 24,012 | 24,012 |
  | graphs that verify | 13,039 | 13,047 |
  | lowered lines compared | 496,987 | 697,105 |
  | `cmp` lines compared | 2,806 | 4,696 |
  | control disagrees | 1,246 | 1,242 |

  Sectioned documents are longer, hence the extra lines. The Section classes drew 17 to
  45 cases each, and every one failed its aimed-at check in both implementations.
  `results/pg3_crosscheck.json` now holds this run; the PG-3 figures in the table above
  and in 10.1 are from the earlier run.


* **Not checked yet: that a Section is the field it names (security review, LOW).**
  * **What passes today.** V5 checks only that a Section's type is in the schema's
    Section vocabulary. So all of these verify:
    * a `lab_data` Section over the narrative's bytes;
    * a Section spanning the whole document;
    * two Sections of one type;
    * a Section covering a header line.
  * **Why nothing breaks today.** No rule reads Section membership: the ADJ110 rulebook
    grades a sectioned graph exactly as its flat graph.
  * **The gate.** **PG-1.2** must add a layout check in both implementations and the
    cross-check before any rule reads Sections ("troponin only in `LAB_DATA`").
    * **Source.** The check is driven by the task schema, which gives each Section type
      its header text.
    * **What it requires:**
      * exactly that header right before each Section span;
      * the span ends at the next field's separator;
      * each type occurs at most once, with one span, in header order.
    * **Negative controls:** swapped types, a whole-document Section, a duplicate type,
      and header bytes inside a Section.
  * **The same rule for other nodes.** In a sectioned graph, document-level `Entity`
    nodes with spans and `Discarded` nodes must also lie inside some Section.
