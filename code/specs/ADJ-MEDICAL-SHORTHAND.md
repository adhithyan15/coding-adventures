# Medical shorthand → grounded ADJ → CPU execution and replay

## Scope

First vertical slice of the local medical language-to-ADJ programme. A local
open-weights model reads an immutable UTF-8 note and emits typed assertions,
uncertainties and questions with verbatim evidence. A deterministic emitter
produces ADJ; existing `adj-lang-cli` and `adj-verify` execute, explain and check
it. Python orchestrates; it contains no medical inference evaluator.

Implementation lives in `data/medical-shorthand/`. This is an experimental
application, not a claim of broad medical accuracy or a trained replacement for
the ADJ106/107 extractors. The first live producer is the existing permissively
licensed Phi-4-mini GGUF teacher; a future small extractor implements the same
contract. Test fixtures are identified as fixtures, excluded from training.

## Interpretation contract

Model output is one JSON object with `items` and `discards` arrays. Each item has
`kind` (`fact`, `uncertainty`, `query`), `quote`, optional zero-based `occurrence`, `subject`,
`predicate`, `value`, `polarity`, `certainty` and `time`. Semantic identifiers are
lowercase ADJ atoms; fixed structural labels constrain kind, polarity, certainty
and time. No raw ADJ, rules, imports or arbitrary executable strings are accepted
from a producer. A query is recorded as a question, never asserted as its answer.
Questions have `polarity: unknown`: they do not assert presence or absence.
The pilot queries the recorded status of a named concept and returns any
supported finding's explicit polarity. It does not yet represent arbitrary
why/how or compound medical questions. Assertions still require affirmed or
denied polarity. This v2 contract replaces the ambiguous v1 query-polarity slot
after live local runs exposed that confusion; v1 bundles require v1 software.
An uncertainty cannot be upgraded to a certain observation. Explicitly denied
and family-subject assertions remain distinct from positive patient assertions.

Offsets are computed over the original bytes from exact quoted occurrences.
Uniquely occurring quotes need no model-supplied occurrence count; an ambiguous
repeated quote without an explicit occurrence is rejected. Constrained decoding
binds kind and certainty together. A small explicit abbreviation glossary is
part of the versioned pilot prompt, not a claim of open medical vocabulary
accuracy. Validation feedback may request a bounded new extraction; every
attempt is retained. No accepted model output is silently repaired by hand.
Spans can overlap. Every uncovered non-layout span is retained as an explicit
uninterpreted fragment and clarification need. Missing evidence is not negation.
Discard entries require a nonempty reason; they remain in the record for review.
Byte validity does not establish semantic entailment.

The ADJ surface uses `finding(subject,predicate,value,polarity,certainty,time)`
and `asked(subject,predicate,value,time)` relations. Uncertainty is a finding with
`possible` certainty, not the language's likelihood-ratio `uncertain` marker:
that marker has different semantics. Model interpretations have `inferred`
trust. Each emitted input assertion carries quote, byte offset and snapshot.

The separately pinned demonstration rulebook contains only workflow rules:
possible findings need clarification; a question about such a finding remains
open. It supplies no diagnostic or treatment recommendation. Every policy rule
cites its own policy snapshot. Questions query only certain findings. Query
answers and workflow conclusions are computed by ADJ.

## Recording and replay

An exclusive new bundle contains source bytes, raw completion, validated
interpretation, program, policy bytes, snapshots, producer metadata, binary
digests, CPU result, verification result, explanation and a manifest of file
digests. Hashes detect drift relative to the manifest; they are not signatures
or independent proof of authorship. Reject unsafe manifest paths.

Before executing, pin-check files and executables. Verify the snapshot anchors
and require native verification to be fully verified, not only exit zero. Probe
every emitted fact with binding queries so unused input citations are checked.
Replay validates bundle digests, deterministically rebuilds the program from
recorded interpretation/policy, executes the pinned binaries without a model,
and compares result, verification and explanation bytes. Any mismatch fails.
Record query search truncation as failure. Replay uses an isolated scratch
directory and does not mutate the bundle. A reviewed extraction correction is a
new bundle. Offline capability is tested where network isolation is available;
absence of remote calls alone is not a sandbox claim.

The native verifier must partition variable-binding recall queries exactly as
the execution CLI does: verify their SLD proofs, but do not feed them into the
ground-hypothesis likelihood-ratio differential. Otherwise fully anchored recall
proofs are accompanied by empty LR placeholder proofs and incorrectly lose the
`fully_verified` verdict. Ground hypotheses must continue through both relevant
verification paths. Share the variable-detection helper between the binaries.

## Synthetic pipeline

Generate structured case specifications deterministically from seed and index,
covering polarity, uncertainty, questions, subjects and rendering styles. Hash
the scenario family to a split *before* rendering so paraphrases stay together.
Use the pinned local permissive teacher to render the note and a separate
extraction call to label it without revealing the gold specification. Run the
same byte/compiler/CPU gates as the demo and compare the resulting interpretation
with intended assertions/questions. A sampled intended specification alone is
not a gold label. Extra assertions, dropped questions and changed scope fail the
comparison. Independently audit semantics before exporting training examples.

Use one exclusive record per deterministic specification ID, resumable after
interruptions. A run manifest pins seed, specification, prompts, schema, producer,
policy and native binaries; changing these refuses resume. Files are atomically
published with the candidate JSON as the completion marker. Existing records
are integrity-checked before skipping. Malformed generations are recorded as
rejections, not silently lost. A structural success is a *candidate*, never
automatically reviewed training gold. Export requires a review record naming
the exact candidate digest and an explicit human approval; fixture producers
are never exportable. No Claude-authored narrative is a training example.

## Verification

Pure tests cover UTF-8 byte offsets, repeated quotations, overlapping spans,
injection rejection, polarity/uncertainty/query separation, missing-text
accounting and scenario-family split isolation. Integration tests run the real
ADJ compiler, proof checker and explanation on a frozen test-only shorthand
fixture, exercise unresolved queries and two-hop workflow reasoning, and replay
without invoking a producer. Negative controls mutate source/program/policy,
manifest paths, binaries and recorded results; none may silently pass. Pipeline
tests cover interrupted resume, changed configuration, rejected outputs and the
human-review export gate, using explicitly injected test producers.

## Syntax rewrite, 2026-12-25

The recorded `program.adj` files under `data/medical-shorthand/evidence/` were
rewritten by the ADJ trust codemod (`trust X` to `@trust(X)`), and the content
manifests that list them were re-pinned. For example
`model-knowledge-v1/ARTIFACTS.json` went from
`9e8c87caa95f8456685fa4dccd668f95429a044faa1154bcda0dc07ac3fc8d39` to
`26fb5ef9c4f79edc88f72044ceaa932221938f61e4cfa58c080b3e1309794e4f`,
`pointer-2026/ARTIFACTS.json` from
`2b7ac3e515641634881936438ff0d50333311fd25c7739a1c542df1eae18f6fa` to
`6498a49a449aca2d2d50f50ba932c9f5d0eb738392a1dd3c0490be8cce4ea9eb`, and
`synthetic-bootstrap-v1/ARTIFACTS.json` from
`0de59d4656de43acb283db34c67e4d82b6c8165814e730e9bb4d705d85956a44` to
`1cfa1ceaf2926b5f343d438b984e79f4d37efa218d444c3feb9e6e9d3ad25a97`.
`data/adj-trust-resyntax-2026-12-25.tsv` lists old and new digests for the rewritten or re-pinned frozen evidence files.
Recorded outputs, binary and software hashes, and the digests that replay results
and revision lineage recorded are those of the original runs. The rewritten
bundles therefore do not replay as they stand; replay uses the bundle from commit
`12e4d47fa08c6a3c127c04b5148aedda106c444f`. Meaning is unchanged: see [ADJ-ANNOTATIONS](ADJ-ANNOTATIONS.md) section 13.
